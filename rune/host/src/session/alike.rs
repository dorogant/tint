//! The artists that the listeners of another play too, on that artist's page.
//!
//! They come from a few questions to others and one to Spotify, which take some seconds, so they
//! are kept for a while. One artist is asked about at a time: whoever goes from page to page is
//! asked about when they stay.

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

/// The cards of those like the artist with this ID. One with several pages is the one that has a portrait.
fn find(client: &Client, source: &Source, artist: &str) -> Result<Vec<Card>, Trouble> {
    let like = source.of(artist).map_err(|Unavailable| Trouble::Source)?;
    if like.is_empty() {
        return Ok(Vec::new());
    }
    let known = client.artists(&like.concat()).map_err(Trouble::Spotify)?;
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
        let Some(key) = self.showing.clone().filter(|_| !self.asks_alike) else { return };
        let Some(id) = uri::id(&key, Kind::Artist).map(str::to_owned) else { return };
        if matches!(state.library.alike.get(&key), Some(Loadable::Loading | Loadable::Ready(_))) {
            return;
        }
        self.asks_alike = true;
        state.library.alike.insert(key.clone(), Loadable::Loading);
        let (source, answers) = (self.alike.clone(), self.answers.clone());
        self.run(move |client| {
            let cards = answers.as_ref().and_then(|answers| answers.alike(&key)).map_or_else(
                || {
                    let cards = find(client, &source, &id)?;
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

    pub(super) fn found_alike(&mut self, state: &mut State, key: String, cards: Result<Vec<Card>, Trouble>) -> bool {
        self.asks_alike = false;
        let next = self.showing.as_ref() != Some(&key);
        // Their page was let go meanwhile.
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
            state.library.alike.insert(key, alike);
        }
        if next {
            self.look_alike(state);
        }
        wanted
    }
}
