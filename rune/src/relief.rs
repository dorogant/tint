//! What is known of how loud the parts of the playing song were, for the playhead on Now Playing.
//!
//! Three have to do with it, each on a thread of its own: what hears the song writes it down here, what
//! keeps it between two listenings puts it here when a song starts and takes it away after, and the
//! compositor draws it (`backdrop::playhead`). Each says which song it means. A song begins on the
//! interface's thread, and for a moment the others are still at the last one.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tint_song::relief::bridged;
pub use tint_song::relief::{Levels, Relief, STEPS};

/// The playing song's, shared by whoever holds a clone of it.
#[derive(Clone, Default)]
pub struct SharedRelief(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    /// The address of the song it is of. None while there is no song.
    song: Option<String>,
    relief: Relief,
    /// Goes up whenever there is something else to see.
    version: u64,
    /// Something was written down in it since it was put here.
    news: bool,
    /// It was put here, and the interface doesn't know yet.
    opened: bool,
}

impl SharedRelief {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has it be `song`'s from now on, and hands back the last one's if there is anything new in that.
    pub fn open(&self, song: Option<String>, relief: Relief) -> Option<(String, Relief)> {
        let mut known = self.known();
        let version = known.version + 1;
        let last = std::mem::replace(&mut *known, Known { song, relief, version, news: false, opened: true });
        last.song.filter(|_| last.news).map(|song| (song, last.relief))
    }

    /// What is new in it, for the program's end.
    pub fn news(&self) -> Option<(String, Relief)> {
        let mut known = self.known();
        if !std::mem::take(&mut known.news) {
            return None;
        }
        Some((known.song.clone()?, known.relief.clone()))
    }

    /// Lets `write` add to it, if it is `song`'s. `write` says whether it did.
    pub fn add(&self, song: &str, write: impl FnOnce(&mut Relief) -> bool) {
        let mut known = self.known();
        if known.song.as_deref() == Some(song) && write(&mut known.relief) {
            known.version += 1;
            known.news = true;
        }
    }

    /// Whether some of what comes after `position_ms` in `song` was never heard. Not known yet is no.
    pub fn lacks(&self, song: &str, position_ms: f64, length_ms: f64) -> bool {
        let known = self.known();
        let from = (position_ms / length_ms * STEPS as f64) as usize;
        known.song.as_deref() == Some(song) && length_ms > 0.0 && known.relief.lacks(from, bridged(length_ms))
    }

    /// Whether another song's came since this was last asked. While nothing plays the window is drawn for no
    /// other reason.
    pub(crate) fn came(&self) -> bool {
        std::mem::take(&mut self.known().opened)
    }

    /// Its version, and what `song` looks like as far as it is known, unless that is what `seen` was.
    pub(crate) fn look(&self, seen: Option<Look>, song: Option<&str>, length_ms: f64) -> Option<(Look, Relief)> {
        let known = self.known();
        let look = Look { version: known.version, own: known.song.as_deref() == song, bridged: bridged(length_ms) };
        (seen != Some(look)).then(|| (look, if look.own { known.relief.clone() } else { Relief::default() }))
    }
}

/// Which relief was looked at, and whether it was that of the song that was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    version: u64,
    own: bool,
    /// How many steps without a sound are no hole in a song of this length.
    pub bridged: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn half() -> Relief {
        Relief::of(|step| (step < STEPS / 2).then_some([-20.0, -18.0, -40.0]))
    }

    /// What a listener does with it: all of the song is as loud as this.
    fn whole(relief: &mut Relief) -> bool {
        *relief = Relief::of(|_| Some([-10.0; 3]));
        true
    }

    #[test]
    fn what_is_heard_of_one_song_is_not_written_down_for_another() {
        let shared = SharedRelief::default();
        shared.add("a", whole);
        assert!(shared.news().is_none(), "there is no song yet");
        assert!(shared.open(Some("a".into()), half()).is_none());
        // The last of the song before is heard after this one has begun.
        shared.add("b", whole);
        assert!(shared.open(Some("b".into()), Relief::default()).is_none(), "nothing was added to it");
        shared.add("b", whole);
        // From one song to the next and back: each takes along what it had.
        let (song, relief) = shared.open(Some("a".into()), half()).expect("the last one's");
        assert!(song == "b" && !relief.lacks(0, 3));
        assert!(shared.open(None, Relief::default()).is_none());
        shared.add("a", whole);
        assert!(shared.news().is_none());
    }

    #[test]
    fn what_is_new_is_handed_over_once() {
        let shared = SharedRelief::default();
        shared.open(Some("a".into()), half());
        shared.add("a", |_| false);
        assert!(shared.news().is_none(), "nobody wrote anything");
        shared.add("a", whole);
        assert!(shared.news().is_some() && shared.news().is_none());
    }

    #[test]
    fn a_song_is_listened_to_for_what_is_missing_ahead() {
        let shared = SharedRelief::default();
        assert!(!shared.lacks("a", 0.0, 200_000.0), "nobody has looked yet what is known of it");
        shared.open(Some("a".into()), half());
        assert!(shared.lacks("a", 0.0, 200_000.0) && shared.lacks("a", 150_000.0, 200_000.0));
        // Not for its last second, nor for a song that isn't on, nor for one that nobody knows the length of.
        assert!(!shared.lacks("a", 199_500.0, 200_000.0) && !shared.lacks("b", 0.0, 200_000.0) && !shared.lacks("a", 0.0, 0.0));
        shared.add("a", whole);
        assert!(!shared.lacks("a", 0.0, 200_000.0));
    }

    #[test]
    fn it_is_looked_at_again_when_there_is_something_else_to_see() {
        let shared = SharedRelief::default();
        shared.open(Some("a".into()), half());
        assert!(shared.came() && !shared.came());
        let (seen, relief) = shared.look(None, Some("a"), 200_000.0).unwrap();
        assert_eq!(relief, half());
        assert!(shared.look(Some(seen), Some("a"), 200_000.0).is_none());
        // Another song begins, and what is known of it comes a moment later.
        let (seen, relief) = shared.look(Some(seen), Some("b"), 200_000.0).unwrap();
        assert_eq!(relief, Relief::default());
        shared.open(Some("b".into()), half());
        let (seen, relief) = shared.look(Some(seen), Some("b"), 200_000.0).unwrap();
        assert_eq!(relief, half());
        shared.add("b", whole);
        assert!(shared.look(Some(seen), Some("b"), 200_000.0).is_some());
    }
}
