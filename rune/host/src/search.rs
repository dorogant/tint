//! Search over an account: asked once the typing rests, more songs as the list
//! ends, and an answer to an older question thrown away.

use crate::{catalog, connect};
use std::time::{Duration, Instant};
use tint_ui::app::State;
use tint_ui::model::{Card, Entry, Loadable, Shelf, ShelfKind};
use tint_ui::search::{Action, Results};
use tint_web::{ApiError, Search, SearchRequest, SearchResults};

pub struct Queries {
    origin: Instant,
    search: Search,
}

impl Queries {
    pub fn new() -> Self {
        Self { origin: Instant::now(), search: Search::new() }
    }

    fn instant(&self, now: f64) -> Instant {
        self.origin + Duration::from_secs_f64(now)
    }

    pub fn deadline(&self) -> Option<f64> {
        self.search.deadline().map(|due| (due - self.origin).as_secs_f64())
    }

    /// The songs found so far, as Spotify has them.
    pub fn songs(&self) -> &[tint_web::Track] {
        self.search.songs()
    }

    pub fn poll(&mut self, now: f64) -> Option<SearchRequest> {
        self.search.poll(self.instant(now))
    }

    pub fn send(&mut self, state: &mut State, action: Action) -> Option<SearchRequest> {
        let shown = &mut state.search;
        if action == Action::More {
            let Loadable::Ready(results) = &mut shown.results else { return None };
            if !results.can_load_more { return None; }
            let request = self.search.load_more_songs()?;
            results.loading_more = true;
            results.error = None;
            return Some(request);
        }
        let now = self.instant(state.now);
        if action == Action::Retry && matches!(shown.results, Loadable::Failed(_)) {
            self.search.set_text("", now);
        }
        if self.search.set_text(&shown.field.text, now) {
            if self.search.is_searching() { shown.begin() } else { shown.settle(Loadable::Idle) }
        }
        None
    }

    pub fn finish(&mut self, state: &mut State, request: SearchRequest, answer: Result<SearchResults, ApiError>) -> bool {
        let error = answer.as_ref().err().map(connect::message);
        if !self.search.finish(&request, answer) {
            return false;
        }
        let shown = &mut state.search;
        // More songs are only asked for once the first have come, so an answer to
        // what is typed now is the first of it, unless its results are up already.
        let more = !shown.looking && shown.results.ready().is_some();
        if let Some(message) = error {
            match &mut shown.results {
                Loadable::Ready(results) if more => (results.loading_more, results.error) = (false, Some(message)),
                _ => shown.settle(Loadable::Failed(message)),
            }
            return true;
        }
        let songs = self.search.songs();
        let after = |from: usize| songs.iter().enumerate().skip(from).map(|(index, track)| Entry::new(index as u64, catalog::track(track)));
        let can_load_more = |from: usize| self.search.can_load_more_songs() && songs.len() > from;
        match &mut shown.results {
            Loadable::Ready(results) if more => {
                let from = results.songs.len();
                results.songs.extend(after(from));
                (results.can_load_more, results.loading_more) = (can_load_more(from), false);
            }
            _ => {
                let shelves = self.search.results().map(shelves).unwrap_or_default();
                shown.settle(Loadable::Ready(Results { songs: after(0).collect(), shelves, can_load_more: can_load_more(0), ..Results::default() }));
            }
        }
        true
    }
}

fn shelves(found: &SearchResults) -> Vec<Shelf> {
    let mut shelves = Vec::new();
    let mut add = |title: &str, kind, cards: Vec<Card>| {
        if !cards.is_empty() {
            shelves.push(Shelf { title: title.into(), kind, cards, more: None });
        }
    };
    if let Some(page) = &found.artists {
        let cards = page.items.iter().map(|artist| Card {
            uri: artist.uri.clone(),
            title: artist.name.clone(),
            subtitle: None,
            art: catalog::art(&artist.images),
        });
        add("Artists", ShelfKind::Artists, cards.collect());
    }
    if let Some(page) = &found.albums {
        add("Albums", ShelfKind::Covers, page.items.iter().map(catalog::album_card).collect());
    }
    if let Some(page) = &found.playlists {
        let cards = page.items.iter().map(|playlist| Card {
            subtitle: playlist.owner.display_name.clone(),
            ..catalog::playlist_card(playlist)
        });
        add("Playlists", ShelfKind::Covers, cards.collect());
    }
    shelves
}
