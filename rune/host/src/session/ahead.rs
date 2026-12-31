//! What comes after the song that is on. Spotify is asked once for some twenty songs, and again
//! when another one comes than the next of them, or when something was changed. While a song plays,
//! the cover, the colours and the words of the next are fetched, and are there as it begins. On
//! another device it is shown as soon as Next is pressed: Spotify's word for it takes a second,
//! most of it spent waiting until Spotify knows itself.

use super::{PICK_PATIENCE, Picked, Session};
use crate::catalog;
use crate::connect::Job;
use std::collections::VecDeque;
use tint_ui::app::State;
use tint_ui::model::Track;
use tint_ui::transport::{Playback, Repeat};
use tint_web::ApiError;

/// How far Spotify's queue may be behind its player, in seconds.
const FOLLOWS: f64 = 1.5;

/// How long it is left alone after an answer that was of no use.
const AGAIN: f64 = 10.0;

/// After so many of those a song plays on without anybody knowing what comes next.
const TRIES: u8 = 3;

/// With fewer songs known than this more are asked for: the next, and the one that is the next as
/// soon as that is on.
const FEW: usize = 2;

/// How many songs back Previous is known.
const BEHIND: usize = 50;

/// The current song and the ones after it.
pub type Queued = (Option<Track>, Vec<Track>);

/// Where it isn't offered Spotify plays a song from another of its addresses, and names that.
fn same(one: &Track, other: &Track) -> bool {
    let by = |track: &Track| track.artists.first().map(|artist| artist.name.clone());
    one.uri == other.uri || (one.name == other.name && by(one) == by(other))
}

#[derive(Default)]
pub(super) struct Ahead {
    /// The song that is on. As the queue tells of it, or as the bar does until that has answered.
    on: Option<Track>,
    songs: VecDeque<Track>,
    /// The ones it came after, the last of them at the end.
    behind: Vec<Track>,
    /// Shuffle and repeat. Other songs come when they change.
    manner: (Option<bool>, Repeat),
    /// Nothing more is to be asked about the song that is on.
    told: bool,
    /// Answers about it that were of no use.
    tries: u8,
    /// The questions so far, and the number of the one an answer is on its way to.
    asked: u64,
    asking: Option<u64>,
    /// Spotify isn't asked before this, on the app clock.
    rest: f64,
    /// When it is. Only while somebody looks and a song plays.
    pub due: Option<f64>,
}

impl Ahead {
    /// A song was put in between: what comes is asked for anew.
    pub fn grown(&mut self, now: f64) {
        self.songs.clear();
        (self.told, self.tries, self.asking) = (false, 0, None);
        self.rest(now + FOLLOWS);
    }

    /// Spotify isn't asked before `until`.
    pub fn rest(&mut self, until: f64) {
        self.rest = self.rest.max(until);
    }

    /// The computer has slept, for longer than this can tell.
    pub fn woken(&mut self) {
        self.rest = 0.0;
    }

    /// Something else is to play, or in another order. What came before it is no longer what
    /// Previous goes to.
    pub fn forget(&mut self, now: f64) {
        self.behind.clear();
        self.grown(now);
    }

    /// `song` is on, and no other is on its way.
    fn follow(&mut self, now: f64, song: &Track, manner: (Option<bool>, Repeat)) {
        if self.manner != manner {
            self.manner = manner;
            self.forget(now);
        }
        let is = |known: Option<&Track>| known.is_some_and(|known| known.uri == song.uri);
        let as_good_as = |known: Option<&Track>| known.is_some_and(|known| same(known, song));
        if is(self.on.as_ref()) {
            return;
        }
        if is(self.songs.front()) || (!as_good_as(self.on.as_ref()) && as_good_as(self.songs.front())) {
            self.step(now, true);
        } else if as_good_as(self.on.as_ref()) {
        } else if as_good_as(self.behind.last()) {
            self.step(now, false);
        } else {
            self.forget(now);
            self.on = Some(song.clone());
        }
    }

    fn step(&mut self, now: f64, onward: bool) {
        let Some(to) = (if onward { self.songs.pop_front() } else { self.behind.pop() }) else { return };
        if let Some(from) = self.on.replace(to) {
            if onward {
                self.behind.drain(..(self.behind.len() + 1).saturating_sub(BEHIND));
                self.behind.push(from);
            } else {
                self.songs.push_front(from);
            }
        }
        (self.told, self.tries, self.asking) = (self.songs.len() >= FEW, 0, None);
        self.rest(now + FOLLOWS);
    }

    /// The song a press on Next or on Previous brings while `song` is on the bar, if that is known.
    fn turn(&mut self, now: f64, song: &Track, onward: bool) -> Option<Track> {
        let on = self.on.as_ref().filter(|on| same(on, song))?;
        let to = if onward { self.songs.front() } else { self.behind.last() };
        // Which one comes after a song that repeats itself Spotify's players don't agree on.
        let to = to.filter(|to| !same(to, on) && self.manner.1 != Repeat::Track)?.clone();
        self.step(now, onward);
        Some(to)
    }

    /// The address of the album of `song`, if that is the one that is on. One of the same name isn't
    /// enough here: it may be on another album.
    fn album_of(&self, song: &str) -> Option<&str> {
        self.on.as_ref().filter(|on| on.uri == song)?.album.as_ref()?.uri.as_deref()
    }

    /// The next song, unless it is this one again.
    fn next(&self) -> Option<&Track> {
        self.songs.front().filter(|next| self.on.as_ref().is_some_and(|on| !same(on, next)))
    }

    /// The number of a question Spotify is to be asked now. `wanted` while somebody looks and a song plays.
    fn ask(&mut self, now: f64, wanted: bool) -> Option<u64> {
        let lacks = wanted && !self.told && self.asking.is_none() && self.on.is_some();
        self.due = lacks.then(|| self.rest.max(now));
        self.due.take_if(|due| *due <= now)?;
        self.asked += 1;
        self.asking = Some(self.asked);
        self.asking
    }

    /// Takes in the answer to `question`. One about another song, or from before something was
    /// changed, says nothing.
    pub fn answered(&mut self, now: f64, question: u64, answer: Result<Queued, ApiError>) {
        if self.asking != Some(question) {
            return;
        }
        self.asking = None;
        let wait = match answer {
            Ok((Some(current), songs)) if self.on.as_ref().is_some_and(|on| same(on, &current)) => {
                self.on = Some(current);
                self.songs = songs.into();
                self.told = true;
                return;
            }
            Err(ApiError::RateLimited { retry_after }) => retry_after.max(AGAIN),
            // Its queue is still that of the song before.
            _ => AGAIN,
        };
        self.tries += 1;
        self.told = self.tries >= TRIES;
        self.rest(now + wait);
    }
}

impl Session {
    /// Follows the song that is on, asks what comes after it and has that one's things fetched.
    pub(super) fn look_ahead(&mut self, state: &State) {
        let (now, player) = (state.now, &state.player);
        let certain = self.aside.is_none() && self.picked.is_none() && self.waiting.is_none() && self.commands == 0 && (self.playing_here || self.device.is_some());
        let on = player.track.as_ref().filter(|_| certain && player.transport.playback == Playback::Playing);
        if let Some(song) = on {
            self.ahead.follow(now, song, (player.transport.shuffle, player.transport.repeat));
        }
        if let Some(question) = self.ahead.ask(now, self.visible && on.is_some()) {
            self.worker.send(Job::Ahead(question));
        }
        let next = self.ahead.next().filter(|_| self.visible);
        self.words.expect(next);
        let cover = |song: &Track| song.art.clone();
        let shown = player.track.as_ref().and_then(cover).zip(self.ahead.on.as_ref().and_then(cover));
        self.covers.expect(next.and_then(cover).zip(shown).and_then(|(next, (shown, on))| catalog::alike(&shown, &on, &next)));
    }

    /// The address of the album of `song`, where Spotify has told of it before. Soloist names the
    /// album of what it plays without one, and the queue and the lists that were read have it.
    pub(super) fn album_of(&self, song: &str) -> Option<String> {
        let listed = || self.known(song)?.album.as_ref().map(|album| album.uri.as_str());
        self.ahead.album_of(song).or_else(listed).map(str::to_owned)
    }

    /// Next or Previous was pressed for another device: the song it goes to is on the bar at once,
    /// if it is known. It is a guess, and Spotify may know better.
    pub(super) fn turn(&mut self, state: &mut State, onward: bool) {
        let Some(from) = state.player.track.clone() else { return };
        let Some(to) = self.ahead.turn(state.now, &from, onward) else { return };
        let mut passed = self.picked.take().and_then(|picked| picked.passed).unwrap_or_default();
        passed.push(from.uri);
        self.picked = Some(Picked { until: state.now + PICK_PATIENCE, passed: Some(passed) });
        Session::pick(state, Some(to));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: (Option<bool>, Repeat) = (Some(false), Repeat::Off);

    fn song(name: &str) -> Track {
        Track { uri: format!("spotify:track:{name}"), name: name.into(), artists: Vec::new(), album: None, duration_ms: 200_000.0, explicit: false, art: None, playable: true }
    }

    fn songs(names: &str) -> Vec<Track> {
        names.split(' ').filter(|name| !name.is_empty()).map(song).collect()
    }

    fn known(ahead: &Ahead) -> (String, String, String) {
        let line = |songs: Vec<&Track>| songs.iter().map(|song| song.name.as_str()).collect::<Vec<_>>().join(" ");
        (line(ahead.behind.iter().collect()), line(ahead.on.iter().collect()), line(ahead.songs.iter().collect()))
    }

    fn lies(behind: &str, on: &str, songs: &str) -> (String, String, String) {
        (behind.into(), on.into(), songs.into())
    }

    /// One that was told `next` comes after A, at 10 seconds.
    fn told(next: &str) -> Ahead {
        let mut ahead = Ahead::default();
        ahead.follow(0.0, &song("A"), PLAIN);
        assert_eq!(ahead.ask(10.0, true), Some(1));
        ahead.answered(10.0, 1, Ok((Some(song("A")), songs(next))));
        ahead
    }

    #[test]
    fn one_question_is_enough_until_few_songs_are_left() {
        let mut ahead = Ahead::default();
        assert_eq!(ahead.ask(0.0, true), None, "nothing is on");
        ahead.follow(1.0, &song("A"), PLAIN);
        // Its queue follows a moment later.
        assert_eq!((ahead.ask(1.0, true), ahead.due), (None, Some(2.5)));
        assert_eq!((ahead.ask(9.0, false), ahead.due), (None, None), "nobody looks");
        assert_eq!(ahead.ask(9.0, true), Some(1));
        assert_eq!((ahead.ask(9.5, true), ahead.due), (None, None), "it has been asked");
        ahead.answered(9.6, 1, Ok((Some(song("A")), songs("B C D"))));
        for (now, on) in [(200.0, "B"), (400.0, "C")] {
            assert_eq!(ahead.next().map(|next| next.name.as_str()), Some(on));
            ahead.follow(now, &song(on), PLAIN);
            let asks = ahead.ask(now + 2.0, true);
            assert_eq!(asks.is_some(), on == "C", "after {on}");
        }
        assert_eq!(known(&ahead), lies("A B", "C", "D"));
        // At the end of a list there is no more, which is as good an answer.
        ahead.answered(403.0, 2, Ok((Some(song("C")), songs("D"))));
        assert_eq!((ahead.ask(500.0, true), ahead.due), (None, None));
    }

    #[test]
    fn another_song_than_the_next_and_another_order_are_asked_about() {
        let mut ahead = told("B C D");
        ahead.follow(20.0, &song("X"), PLAIN);
        assert_eq!(known(&ahead), lies("", "X", ""));
        let about_x = ahead.ask(22.0, true).unwrap();
        // The answer for a song that has gone since says nothing.
        ahead.follow(23.0, &song("Y"), PLAIN);
        ahead.answered(24.0, about_x, Ok((Some(song("X")), songs("Z"))));
        assert_eq!(known(&ahead), lies("", "Y", ""));

        let mut ahead = told("B C D");
        for manner in [(Some(true), Repeat::Off), (Some(true), Repeat::Context)] {
            ahead.follow(30.0, &song("A"), manner);
            assert_eq!(known(&ahead), lies("", "A", ""));
            let question = ahead.ask(32.0, true).unwrap_or_else(|| panic!("{manner:?}"));
            ahead.answered(32.0, question, Ok((Some(song("A")), songs("D B C"))));
        }
    }

    /// Shuffle was pressed while a slow answer about the same song was on its way.
    #[test]
    fn an_answer_from_before_another_order_says_nothing() {
        let mut ahead = Ahead::default();
        ahead.follow(0.0, &song("A"), PLAIN);
        let first = ahead.ask(10.0, true).unwrap();
        ahead.follow(11.0, &song("A"), (Some(true), Repeat::Off));
        let second = ahead.ask(13.0, true).unwrap();
        ahead.answered(14.0, first, Ok((Some(song("A")), songs("B C D"))));
        assert_eq!(ahead.next(), None);
        ahead.answered(15.0, second, Ok((Some(song("A")), songs("D B C"))));
        assert_eq!(known(&ahead), lies("", "A", "D B C"));
    }

    #[test]
    fn a_queue_that_is_behind_is_asked_again_and_not_for_ever() {
        let mut ahead = Ahead::default();
        ahead.follow(0.0, &song("B"), PLAIN);
        for asked in [1.5, 11.5, 21.5] {
            assert_eq!((ahead.ask(asked - 0.1, true), ahead.due), (None, Some(asked)));
            let question = ahead.ask(asked, true).unwrap();
            ahead.answered(asked, question, Ok((Some(song("A")), songs("B C"))));
            assert_eq!(ahead.next(), None);
        }
        assert_eq!((ahead.ask(1_000.0, true), ahead.due), (None, None));
        // With the next song it is worth another try. Spotify may want to be left alone for longer.
        ahead.follow(1_000.0, &song("C"), PLAIN);
        let question = ahead.ask(1_002.0, true).unwrap();
        ahead.answered(1_002.0, question, Err(ApiError::RateLimited { retry_after: 60.0 }));
        assert_eq!((ahead.ask(1_003.0, true), ahead.due), (None, Some(1_062.0)));
    }

    #[test]
    fn a_press_goes_to_the_next_song_and_back() {
        let mut ahead = told("B C D");
        let mut press = |on: &str, onward| ahead.turn(50.0, &song(on), onward).map(|to| to.name);
        assert_eq!(press("A", false), None, "what was before it nobody saw");
        assert_eq!(press("A", true).as_deref(), Some("B"));
        assert_eq!(press("B", true).as_deref(), Some("C"));
        assert_eq!(press("C", false).as_deref(), Some("B"));
        assert_eq!(press("X", true), None, "another song is on the bar");
        assert_eq!(known(&ahead), lies("A", "B", "C D"));
        // It is refused, and the song before is on after all.
        ahead.follow(51.0, &song("A"), PLAIN);
        assert_eq!(known(&ahead), lies("", "A", "B C D"));
        // One that comes round again is no news, and neither is what follows it.
        let mut ahead = told("A B");
        assert_eq!(ahead.next(), None);
        assert_eq!(ahead.turn(50.0, &song("A"), true), None);
        let mut ahead = told("B C");
        ahead.manner.1 = Repeat::Track;
        assert_eq!(ahead.turn(50.0, &song("A"), true), None);
    }

    #[test]
    fn a_song_that_plays_from_another_of_its_addresses_is_the_one_that_was_to_come() {
        let mut ahead = told("B C D");
        let moved = Track { uri: "spotify:track:elsewhere".into(), ..song("B") };
        for now in [60.0, 61.0] {
            ahead.follow(now, &moved, PLAIN);
            assert_eq!(known(&ahead), lies("A", "B", "C D"));
        }
        // Two recordings of one name are two songs.
        let mut ahead = told("B C D");
        ahead.songs[0] = Track { uri: "spotify:track:live".into(), ..song("A") };
        ahead.follow(70.0, &ahead.songs[0].clone(), PLAIN);
        assert_eq!(known(&ahead), lies("A", "A", "C D"));
    }
}
