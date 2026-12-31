//! What a start with shuffle on takes along. Spotify mixes only what it is started with, and a list of songs goes into
//! a request two hundred at a time: these are from all over it, and not the ones round the picked song.
//!
//! Liked Songs has no address a song of it could be started at, so it always goes as such a list, and its page
//! has as many as the listener has scrolled past. More are read for the mix, a few pages from anywhere at each start.

use super::{COMPANY_PATIENCE, Loaded, Session, request_here};
use crate::connect::Job;
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashSet};
use std::hash::BuildHasher;
use std::thread;
use tint_ui::app::State;
use tint_ui::model::{Library as Shown, Play, Track};
use tint_ui::transport::Playback;
use tint_web::{ApiError, Paging, PlaybackStart, SavedTrack};

/// How many songs a page of Liked Songs has.
const PAGE: usize = 50;

/// So many pages are read at a start, all at once: with the first of them that is a request full of songs.
const PAGES: usize = 4;

/// `count` of `among`, whichever they are, in the order they were in.
fn any<T: Clone>(among: &[T], count: usize) -> Vec<T> {
    let dice = RandomState::new();
    let mut places: Vec<usize> = (0..among.len()).collect();
    places.sort_by_cached_key(|place| dice.hash_one(place));
    places.truncate(count);
    places.sort_unstable();
    places.into_iter().map(|place| among[place].clone()).collect()
}

/// The part of `songs` that goes into a request, and where in it the one at `at` is: from all over the
/// list where it is to be mixed, or else the ones round it. They stay in the list's order, for when shuffle is turned off.
pub(super) fn part<T: Clone>(songs: &[T], at: usize, mixed: bool) -> (Vec<T>, usize) {
    if !mixed || songs.len() <= PlaybackStart::LIST_LIMIT {
        let (window, position) = PlaybackStart::window(songs, at);
        return (window.to_vec(), position);
    }
    let others: Vec<usize> = (0..songs.len()).filter(|place| *place != at).collect();
    let mut places = any(&others, PlaybackStart::LIST_LIMIT - 1);
    let position = places.partition_point(|place| *place < at);
    places.insert(position, at);
    (places.into_iter().map(|place| songs[place].clone()).collect(), position)
}

/// All the songs of the list `play` names song by song.
pub(super) fn whole(play: &Play) -> Option<Vec<String>> {
    if let Play::Among { songs, .. } = play { Some(songs.clone()) } else { None }
}

/// The listener has turned shuffle on, and what plays may be only a part of its list.
#[derive(Clone, Copy, PartialEq)]
enum Widen {
    Asked,
    /// More of Liked Songs was asked for as well.
    Read,
}

/// What is known of the listener's lists only for this.
#[derive(Default)]
pub(super) struct Mixing {
    /// The pages of Liked Songs that were read for a mix, by their place in it.
    pages: BTreeMap<usize, Vec<String>>,
    reading: bool,
    /// The songs that were put in the queue by hand: they needn't be in the list that plays.
    pub(super) queued: HashSet<String>,
    /// What was started last was from all over its list.
    wide: bool,
    widen: Option<Widen>,
}

impl Mixing {
    /// A start was sent, and it was `mixed` or in order.
    pub(super) fn sent(&mut self, mixed: bool) {
        (self.wide, self.widen) = (mixed, None);
    }

    pub(super) fn widen(&mut self) {
        self.widen = Some(Widen::Asked);
    }
}

impl Session {
    /// Asks for songs from anywhere in Liked Songs to mix with. False when all of them are known.
    pub(super) fn strew(&mut self) -> bool {
        if self.mixing.reading {
            return true;
        }
        let Some(listed) = self.lists.get(Shown::SONGS).filter(|listed| !listed.is_whole()) else { return false };
        let all = listed.list.total().map_or(0, |total| (total as usize).div_ceil(PAGE));
        let unread: Vec<usize> = (listed.list.entries().len() / PAGE..all).filter(|page| !self.mixing.pages.contains_key(page)).collect();
        let pages = any(&unread, PAGES);
        if pages.is_empty() {
            return false;
        }
        self.mixing.reading = true;
        self.run(move |client| {
            thread::scope(|scope| {
                let pages: Vec<_> = pages.into_iter().map(|page| (page, scope.spawn(move || client.saved_tracks(page * PAGE)))).collect();
                Loaded::Strewn(pages.into_iter().filter_map(|(page, answer)| Some((page, answer.join().ok()?))).collect())
            })
        });
        true
    }

    /// Those songs have come, or some of them, or none: the one that was picked waits no longer.
    pub(super) fn strewn(&mut self, state: &mut State, pages: Vec<(usize, Result<Paging<SavedTrack>, ApiError>)>) -> bool {
        self.mixing.reading = false;
        for (page, answer) in pages {
            match answer {
                Ok(answer) => {
                    let songs = answer.items.into_iter().filter(|saved| saved.track.is_catalog_track());
                    self.mixing.pages.insert(page, songs.map(|saved| saved.track.uri).collect());
                }
                Err(error) => self.heard(&error),
            }
        }
        let waits = self.waiting.as_ref().is_some_and(|(play, _)| play.page() == Some(Shown::SONGS) && state.player.goes_shuffled(play));
        if waits {
            self.go_ahead(state);
        }
        waits
    }

    /// The first of Liked Songs are here for a song that waits to be mixed with all of them. False when it needs no more.
    pub(super) fn strew_on(&mut self, state: &State) -> bool {
        let asks = self.strew();
        if let Some((_, until)) = self.waiting.as_mut().filter(|_| asks) {
            *until = state.now + COMPANY_PATIENCE;
        }
        asks
    }

    /// The first of Liked Songs, as far as they are here, and to be `mixed` those from further down that are known as well.
    pub(super) fn liked_songs(&self, mixed: bool) -> Vec<String> {
        let rows = self.lists.get(Shown::SONGS).map_or(&[][..], |listed| listed.list.entries());
        let rows = rows.iter().filter(|entry| entry.track.is_catalog_track()).map(|entry| &entry.track.uri);
        // Of the rows one that is unliked goes by itself.
        let read = self.mixing.pages.values().filter(|_| mixed).flatten().filter(|song| self.library.is_liked(song) != Some(false));
        let mut seen = HashSet::new();
        rows.chain(read).filter(|song| seen.insert(song.as_str())).cloned().collect()
    }

    /// Shuffle was turned on while songs play that were sent as a list in order: at most two hundred round the one that
    /// was picked, and of Liked Songs often the fifty on its page. Spotify would mix no others, so the song is started again
    /// where it is, with some from all over the list. That is a short gap in the sound, and there is no other way to change
    /// what comes after it. It waits for a song that is paused or still loads. True when something was started.
    pub(super) fn widen(&mut self, state: &mut State) -> bool {
        let Some(widen) = self.mixing.widen else { return false };
        if state.player.transport.shuffle != Some(true) || self.aside.is_some() {
            self.mixing.widen = None;
            return false;
        }
        let unsure = self.picked.is_some() || self.waiting.is_some() || self.held.is_some() || self.commands > 0;
        if unsure || self.mixing.reading || state.player.transport.playback != Playback::Playing {
            return false;
        }
        let Some(play) = self.narrow(state) else {
            self.mixing.widen = None;
            return false;
        };
        let (liked, sent) = (play.page() == Some(Shown::SONGS), state.player.origin.as_ref().map_or(0, |origin| origin.songs.len()));
        if liked && widen == Widen::Asked && self.strew() {
            self.mixing.widen = Some(Widen::Read);
            return false;
        }
        self.mixing.widen = None;
        if liked && self.liked_songs(true).len() <= sent {
            return false;
        }
        self.go_on_mixed(state, play);
        true
    }

    /// The song that is on, as one of the list it was sent with, where that was only a part.
    fn narrow(&self, state: &State) -> Option<Play> {
        let player = &state.player;
        let elsewhere = self.playing_here && self.here.as_ref().is_some_and(|here| here.is_elsewhere());
        let (origin, track) = (player.origin.as_ref()?, player.track.clone()?);
        if self.mixing.wide || !player.listed || elsewhere {
            return None;
        }
        let page = origin.page.clone();
        let play = if page == Shown::SONGS {
            Play::InContext { context: page, track, index: None }
        } else {
            let at = origin.songs.iter().position(|song| *song == track.uri).filter(|_| origin.songs.len() > PlaybackStart::LIST_LIMIT)?;
            Play::Among { page, songs: origin.songs.clone(), at, track }
        };
        player.goes_shuffled(&play).then_some(play)
    }

    /// Starts `play` with the song that is on where it is. The bar has it already, and goes on with it.
    fn go_on_mixed(&mut self, state: &mut State, play: Play) {
        let (page, all, Some(track)) = (play.page().map(str::to_owned), whole(&play), play.song().cloned()) else { return };
        let Some(mut start) = self.resolve(state, play) else { return };
        start.come_from(state, page, all);
        start.start.position_ms = Some(state.player.position_ms(state.now) as u32);
        self.mixing.sent(true);
        self.ahead.forget(state.now);
        if let Some(here) = self.here.as_mut().filter(|_| self.playing_here) {
            here.expect(&track);
            here.start(state, request_here(start.start, Some(&track), &[], true), Some(&track), None);
            return;
        }
        let there = self.device.is_some().then_some(state.player.transport);
        self.commanded();
        self.starts += 1;
        self.worker.send(Job::Play { start: start.start, fallback: None, shuffle: None, there, last: self.last.clone() });
    }

    /// The song at `position` in Queue as one of the list that plays, to go on in that. None for one that may not be
    /// in it, which goes on with the rest of Queue: those are twenty songs at most, and shuffle would have no others.
    pub(super) fn of_its_list(&mut self, state: &State, position: usize) -> Option<Play> {
        let track = state.connect.queue.get(position).filter(|_| state.can_play_queued(position))?.clone();
        // What isn't in Queue any more has been played.
        self.mixing.queued.retain(|song| state.connect.queue.iter().any(|track| track.uri == *song));
        let context = state.player.context.clone()?;
        let in_list = self.is_in(state, &context, &track);
        if in_list == Some(false) || in_list.is_none() && self.mixing.queued.contains(&track.uri) {
            return None;
        }
        let within = |context, track| Some(Play::InContext { context, track, index: None });
        if context == Shown::SONGS && state.player.transport.shuffle == Some(true) {
            return within(context, track);
        }
        if let Some(origin) = state.player.origin.as_ref().filter(|origin| state.player.listed && origin.page == context)
            && let Some(at) = origin.songs.iter().position(|song| *song == track.uri)
        {
            return Some(Play::Among { page: context, songs: origin.songs.clone(), at, track });
        }
        if PlaybackStart::takes_offset(&context) || context == Shown::SONGS && in_list == Some(true) { within(context, track) } else { None }
    }

    /// Whether `track` is in the list at `context`, None where not enough of that is here to say.
    fn is_in(&self, state: &State, context: &str, track: &Track) -> Option<bool> {
        if context.starts_with("spotify:album:") {
            return track.album.as_ref().and_then(|album| album.uri.as_deref()).map(|album| album == context);
        }
        let here = state.entries(context).is_some_and(|rows| rows.iter().any(|row| row.track.uri == track.uri));
        let whole = self.lists.get(context).is_some_and(|listed| listed.is_whole());
        (here || whole).then_some(here)
    }
}
