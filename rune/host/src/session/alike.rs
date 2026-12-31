//! The artists that the listeners of another play too, on that artist's page.
//!
//! They come from a few questions to others and one to Spotify, which take some seconds, so they
//! are kept for a while. The row on the page comes first, and the rest of them after it. One row is
//! looked for at a time: whoever goes from page to page is asked about when they stay.

use super::{Loaded, Session};
use crate::alike::{Source, Unavailable};
use crate::catalog;
use crate::connect;
use std::collections::HashSet;
use tint_ui::app::State;
use tint_ui::model::{Card, Loadable};
use tint_web::uri::{self, Kind};
use tint_web::{ApiError, Client};

/// What the page of all of them says where there are none to show.
const BUSY: &str = "Similar artists couldn't be loaded. Try again later.";

pub(super) enum Trouble {
    Source,
    Spotify(ApiError),
}

/// The cards of those like the artist with this ID. `first` gets as many as fill a row as soon as they are known.
fn find(client: &Client, source: &Source, artist: &str, first: impl FnOnce(Vec<Card>)) -> Result<Vec<Card>, Trouble> {
    let shown = |like| {
        // Where Spotify refuses these it is asked again for all of them, and heard then.
        if let Ok(cards) = cards(client, artist, like) {
            first(cards);
        }
    };
    let like = source.of(artist, shown).map_err(|Unavailable| Trouble::Source)?;
    cards(client, artist, like).map_err(Trouble::Spotify)
}

/// One with several pages is the one that has a portrait.
fn cards(client: &Client, artist: &str, like: Vec<Vec<String>>) -> Result<Vec<Card>, ApiError> {
    if like.is_empty() {
        return Ok(Vec::new());
    }
    let known = client.artists(&like.concat())?;
    let mut met = HashSet::from([artist]);
    let cards = like.iter().filter_map(|pages| {
        let mut those = known.iter().filter(|artist| pages.contains(&artist.id)).collect::<Vec<_>>();
        those.sort_by_key(|artist| artist.images.is_empty());
        those.first().filter(|artist| met.insert(&artist.id)).map(|artist| catalog::portrait(artist))
    });
    Ok(cards.collect())
}

impl Session {
    /// Asks who is like the artist whose page shows, unless that is here or another is being asked about.
    pub(super) fn look_alike(&mut self, state: &mut State) {
        let Some(key) = self.showing.clone().filter(|_| self.asks_alike.is_none()) else { return };
        let Some(id) = uri::id(&key, Kind::Artist).map(str::to_owned) else { return };
        if matches!(state.library.alike.get(&key), Some(Loadable::Loading | Loadable::Ready(_))) {
            return;
        }
        self.asks_alike = Some(key.clone());
        state.library.alike.insert(key.clone(), Loadable::Loading);
        let (source, answers) = (self.alike.clone(), self.answers.clone());
        let (loads, wake) = (self.loads.clone(), self.wake.clone());
        self.run(move |client| {
            let cards = answers.as_ref().and_then(|answers| answers.alike(&key)).map_or_else(
                || {
                    let first = |cards| {
                        if loads.send(Loaded::FirstAlike(key.clone(), cards)).is_ok() {
                            wake();
                        }
                    };
                    let cards = find(client, &source, &id, first)?;
                    if let Some(answers) = &answers {
                        answers.set_alike(&key, &cards);
                    }
                    Ok(cards)
                },
                Ok,
            );
            Loaded::Alike(key, cards)
        });
    }

    /// The row on the page is full. More are on their way for the page of all of them, which can take four times
    /// as long, so another artist's row doesn't wait for them.
    pub(super) fn found_first_alike(&mut self, state: &mut State, key: String, cards: Vec<Card>) -> bool {
        let wanted = self.kept.contains(&key);
        if wanted {
            let alike = Loadable::Ready(catalog::others_like(&key, cards));
            state.library.alike.insert(key.clone(), alike);
        }
        self.look_at_next(state, &key);
        wanted
    }

    pub(super) fn found_alike(&mut self, state: &mut State, key: String, cards: Result<Vec<Card>, Trouble>) -> bool {
        // Otherwise their page was let go meanwhile.
        let wanted = self.kept.contains(&key);
        if wanted {
            let alike = match cards {
                Ok(cards) => Loadable::Ready(catalog::others_like(&key, cards)),
                Err(Trouble::Source) => Loadable::Failed(BUSY.into()),
                Err(Trouble::Spotify(error)) => {
                    self.heard(&error);
                    Loadable::Failed(connect::message(&error))
                }
            };
            // A full row stays where the rest couldn't be had.
            let row = matches!(state.library.alike.get(&key), Some(Loadable::Ready(_)));
            if !(row && matches!(alike, Loadable::Failed(_))) {
                state.library.alike.insert(key.clone(), alike);
            }
        }
        self.look_at_next(state, &key);
        wanted
    }

    /// Whoever was asked about has their row, or won't get one. Another page may show by now.
    fn look_at_next(&mut self, state: &mut State, key: &str) {
        if self.asks_alike.take_if(|asked| asked == key).is_some() && self.showing.as_deref() != Some(key) {
            self.look_alike(state);
        }
    }
}
