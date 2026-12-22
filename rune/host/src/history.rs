//! What was listened to in Tint on this computer: one line for each play, in a
//! file of this app's own.
//!
//! `tint-history` decides what counts as a play and keeps the file. It reads and
//! writes at every call, so it lives on a thread here, which is started by the
//! first question or the first play. The other Tint on this computer has a
//! history as well. What this one lacks of it is copied over, so that Stats and
//! Mix don't start from nothing; its file is only ever read.

use crate::catalog;
use crate::vault::Vault;
use rune::Waker;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};
use tint_history::{Calendar, Credit, History, LIMIT, Play, Song, Tracker};
use tint_ui::model::Track;
use tint_ui::stats::{self, Own};

const PLAYS: &str = "plays.jsonl";
/// The other Tint's file as it was when it was last copied from.
const COPIED: &str = "plays-copied.json";

type Job = Box<dyn FnOnce(&mut History) + Send>;

/// The listening history on its thread, which ends with the last `Keeper`.
#[derive(Clone)]
pub struct Keeper {
    vault: Vault,
    jobs: Arc<OnceLock<Sender<Job>>>,
}

impl Keeper {
    pub fn new(vault: Vault) -> Keeper {
        Keeper { vault, jobs: Arc::default() }
    }

    fn run(&self, job: impl FnOnce(&mut History) + Send + 'static) {
        let jobs = self.jobs.get_or_init(|| {
            let (jobs, queue) = mpsc::channel::<Job>();
            let vault = self.vault.clone();
            thread::spawn(move || {
                copy_theirs(&vault);
                let mut history = History::new(vault.folder().map(|folder| folder.join(PLAYS)));
                for job in queue {
                    job(&mut history);
                }
            });
            jobs
        });
        let _ = jobs.send(Box::new(job));
    }

    /// Stores a play, or the longer length of one already stored.
    pub fn keep(&self, play: Play) {
        self.run(move |history| history.record(play));
    }

    /// Works the listener's numbers out as of `now`, in seconds since 1970, and wakes the window.
    pub fn count(&self, now: f64, wake: &Waker) -> Receiver<Own> {
        let (answer, counted) = mpsc::channel();
        let wake = wake.clone();
        self.run(move |history| {
            if answer.send(Own::new(&history.plays(), now, Calendar::local())).is_ok() {
                wake();
            }
        });
        counted
    }

    /// Asks the history something and waits for the answer, for no longer than
    /// `wait`: for threads that may wait, and for the end of the program.
    pub fn ask<T: Send + 'static>(&self, wait: Duration, question: impl FnOnce(&mut History) -> T + Send + 'static) -> Option<T> {
        let (answer, answered) = mpsc::channel();
        self.run(move |history| drop(answer.send(question(history))));
        answered.recv_timeout(wait).ok()
    }

    /// Waits for the plays stored so far. A program that never stored one has none to wait for.
    pub fn flush(&self) {
        if self.jobs.get().is_some() {
            self.ask(Duration::from_secs(2), |_| ());
        }
    }
}

/// Turns what the player shows into plays. The tracker makes a longer play of
/// every second it is told of after the first thirty, so it is told only when
/// the song or the playing changes, and once more when the song is due to count.
#[derive(Default)]
pub struct Recorder {
    tracker: Tracker,
    /// The song it was told of last, and whether that played.
    told: (Option<String>, bool),
    /// When the song that is on counts, in seconds since 1970.
    due: Option<f64>,
}

impl Recorder {
    /// The play to store now, if there is one. `track` is what plays on this
    /// computer; a song on another device isn't one Tint played.
    pub fn follow(&mut self, track: Option<&Track>, playing: bool, now: f64) -> Option<Play> {
        let song = track.map(|track| track.uri.as_str());
        let same = self.told.0.as_deref() == song && self.told.1 == playing;
        if same && self.due.is_none_or(|due| now < due) {
            return None;
        }
        self.told = (song.map(str::to_owned), playing);
        let play = self.tracker.update(track.map(heard).as_ref(), playing, now);
        // A little late, so that the seconds are really there when it is looked at.
        self.due = self.tracker.until_counted().map(|left| now + left + 0.5);
        play
    }

    /// Seconds until it has to be told again, with nothing changing to cause it.
    pub fn wait(&self, now: f64) -> Option<f64> {
        self.due.map(|due| (due - now).max(0.0))
    }
}

fn heard(track: &Track) -> Song {
    Song {
        uri: track.uri.clone(),
        name: track.name.clone(),
        artists: track.artists.iter().map(|artist| Credit { name: artist.name.clone(), uri: artist.uri.clone() }).collect(),
        album: track.album.as_ref().map(|album| album.name.clone()),
        // One address, the size the Mac app stores: the file is read by both.
        cover: track.art.as_ref().and_then(|art| catalog::source(art, 640)).map(str::to_owned),
        duration_ms: track.duration_ms,
    }
}

/// A file's size and time, by which a changed one is told.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Seen {
    bytes: u64,
    /// In milliseconds since 1970.
    modified: u64,
}

/// Brings over what the other Tint has played and this one doesn't know of. Its
/// file is read once each time it has changed, before this app's own is opened.
fn copy_theirs(vault: &Vault) {
    let Some(about) = vault.their_plays().and_then(|theirs| fs::metadata(theirs).ok()).filter(fs::Metadata::is_file) else { return };
    let modified = about.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |since| since.as_millis() as u64);
    let seen = Seen { bytes: about.len(), modified };
    if vault.load::<Seen>(COPIED).as_ref() == Some(&seen) {
        return;
    }
    let copied = vault.their_plays().zip(vault.path(PLAYS)).map(|(theirs, ours)| together(&ours, theirs));
    // A file that can't be read is tried again the next time; its own history stays as it is.
    let Some(Ok(all)) = copied else { return };
    if all.is_none_or(|all| vault.put(PLAYS, &lines(&all))) && let Ok(seen) = serde_json::to_vec(&seen) {
        vault.put(COPIED, &seen);
    }
}

/// Both histories as one, oldest first, or None when theirs has nothing to add.
fn together(ours: &Path, theirs: &Path) -> io::Result<Option<Vec<Play>>> {
    let read = |path: &Path| match File::open(path) {
        // Times are only compared here, so one ahead of the clock is as good as any.
        Ok(file) => Ok(stats::read(file, f64::INFINITY)?.plays),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    };
    let mut all = read(ours)?;
    let mut known: HashMap<(String, u64), usize> = all.iter().enumerate().map(|(index, play)| ((play.uri.clone(), play.played_at.to_bits()), index)).collect();
    let mut news = false;
    for play in read(theirs)? {
        match known.get(&(play.uri.clone(), play.played_at.to_bits())) {
            // Copied while it was still playing, it has gone on since.
            Some(&index) if all[index].listened_seconds < play.listened_seconds => all[index] = play,
            Some(_) => continue,
            None => {
                known.insert((play.uri.clone(), play.played_at.to_bits()), all.len());
                all.push(play);
            }
        }
        news = true;
    }
    all.sort_by(|a, b| a.played_at.total_cmp(&b.played_at));
    all.drain(..all.len().saturating_sub(LIMIT));
    Ok(news.then_some(all))
}

fn lines(plays: &[Play]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(plays.len() * 200);
    for play in plays {
        if serde_json::to_writer(&mut bytes, play).is_ok() {
            bytes.push(b'\n');
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tint_ui::model::{AlbumRef, ArtId, ArtistRef};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("tint-rune-history-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }

        /// This app's own folder beside a made-up other Tint's.
        fn vault(&self) -> Vault {
            Vault::beside(self.0.join("Rune"), &self.0)
        }

        fn theirs(&self) -> PathBuf {
            self.vault().their_plays().unwrap().to_owned()
        }

        fn write_theirs(&self, plays: &[Play]) {
            fs::create_dir_all(self.theirs().parent().unwrap()).unwrap();
            fs::write(self.theirs(), lines(plays)).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const NOON: f64 = 1_797_789_600.0;

    fn play(id: &str, at: f64, seconds: i64) -> Play {
        Play {
            uri: format!("spotify:track:{id}"),
            name: format!("Song {id}"),
            artists: vec!["Artist".into()],
            artist_uris: vec!["spotify:artist:a".into()],
            album: Some("Album".into()),
            cover: None,
            duration_ms: 200_000,
            played_at: NOON + at,
            listened_seconds: seconds,
        }
    }

    fn song(id: &str) -> Track {
        Track {
            uri: format!("spotify:track:{id}"),
            name: format!("Song {id}"),
            artists: vec![ArtistRef { name: "Artist".into(), uri: Some("spotify:artist:a".into()) }],
            album: Some(AlbumRef { name: "Album".into(), uri: None }),
            duration_ms: 200_000.0,
            explicit: false,
            art: Some(ArtId::from("640 https://covers.test/640\n64 https://covers.test/64")),
            playable: true,
        }
    }

    fn kept(keeper: &Keeper) -> Vec<(String, i64)> {
        let plays = keeper.ask(Duration::from_secs(5), History::plays).expect("the history's thread");
        plays.into_iter().map(|play| (play.uri.replace("spotify:track:", ""), play.listened_seconds)).collect()
    }

    fn pairs(plays: &[(&str, i64)]) -> Vec<(String, i64)> {
        plays.iter().map(|(id, seconds)| ((*id).to_owned(), *seconds)).collect()
    }

    /// A frame a sixtieth of a second for a song and a half: a line when the song
    /// counts, one when it is paused and one when it is left, and no others.
    #[test]
    fn a_song_is_written_when_it_counts_and_when_it_stops_and_never_by_the_clock() {
        let (a, b) = (song("a"), song("b"));
        let mut recorder = Recorder::default();
        let mut written = Vec::new();
        for frame in 0..60 * 150 {
            let now = NOON + f64::from(frame) / 60.0;
            let (track, playing) = match frame / 60 {
                0..60 => (&a, true),
                60..70 => (&a, false),
                70..100 => (&a, true),
                _ => (&b, true),
            };
            written.extend(recorder.follow(Some(track), playing, now).map(|play| (play.uri, play.listened_seconds, play.cover)));
        }
        let cover = || Some("https://covers.test/640".to_owned());
        assert_eq!(
            written,
            [
                ("spotify:track:a".into(), 30, cover()),
                ("spotify:track:a".into(), 60, cover()),
                ("spotify:track:a".into(), 90, cover()),
                ("spotify:track:b".into(), 30, cover()),
            ]
        );
        // The end of the program is told of like any other end of a song.
        assert_eq!(recorder.follow(None, false, NOON + 150.0).map(|play| play.listened_seconds), Some(50));
        assert_eq!(recorder.wait(NOON + 150.0), None);
    }

    #[test]
    fn the_recorder_asks_to_be_told_when_the_song_is_due_to_count() {
        let mut recorder = Recorder::default();
        assert_eq!(recorder.wait(NOON), None);
        assert!(recorder.follow(Some(&song("a")), true, NOON).is_none());
        assert_eq!(recorder.wait(NOON + 10.0), Some(20.5));
        // Told late, it isn't owed anything more.
        assert!(recorder.follow(Some(&song("a")), true, NOON + 45.0).is_some());
        assert_eq!(recorder.wait(NOON + 45.0), None);
        // A pause stops the count and the wait with it.
        recorder.follow(Some(&song("b")), true, NOON + 50.0);
        recorder.follow(Some(&song("b")), false, NOON + 60.0);
        assert_eq!(recorder.wait(NOON + 60.0), None);
    }

    #[test]
    fn plays_are_there_the_next_time_and_counted() {
        let folder = Folder::new("kept");
        let keeper = Keeper::new(folder.vault());
        keeper.keep(play("a", -300.0, 31));
        keeper.keep(play("a", -300.0, 180));
        keeper.keep(play("b", -60.0, 60));
        keeper.flush();
        let again = Keeper::new(folder.vault());
        assert_eq!(kept(&again), pairs(&[("b", 60), ("a", 180)]));
        let (woken, wake) = mpsc::channel();
        let woken = std::sync::Mutex::new(woken);
        let wakes: Waker = Arc::new(move || {
            let _ = woken.lock().unwrap().send(());
        });
        let counted = again.count(NOON, &wakes);
        wake.recv_timeout(Duration::from_secs(5)).expect("the window is woken");
        let own = counted.try_recv().expect("the numbers are there when it is");
        assert_eq!(own.numbers(stats::Period::All).plays, 2);
        assert_eq!(own.since(), Some(NOON - 300.0));
        // A window with no folder counts for as long as it is open.
        let bare = Keeper::new(Vault::default());
        bare.keep(play("a", 0.0, 60));
        assert_eq!(kept(&bare), pairs(&[("a", 60)]));
    }

    #[test]
    fn the_other_tints_plays_are_copied_and_its_file_is_only_read() {
        let folder = Folder::new("copied");
        folder.write_theirs(&[play("old", -9000.0, 200), play("on", -5000.0, 40)]);
        let keeper = Keeper::new(folder.vault());
        keeper.keep(play("here", -3000.0, 50));
        assert_eq!(kept(&keeper), pairs(&[("here", 50), ("on", 40), ("old", 200)]));
        drop(keeper);
        // The song that was on there went on, and others were played before and after the one here.
        let theirs = [play("old", -9000.0, 200), play("on", -5000.0, 170), play("before", -4000.0, 35), play("after", -2000.0, 60)];
        folder.write_theirs(&theirs);
        let keeper = Keeper::new(folder.vault());
        assert_eq!(kept(&keeper), pairs(&[("after", 60), ("here", 50), ("before", 35), ("on", 170), ("old", 200)]));
        assert_eq!(fs::read(folder.theirs()).unwrap(), lines(&theirs), "it is the other app's");
        // One that hasn't changed isn't read again: what is cleared here stays cleared.
        keeper.ask(Duration::from_secs(5), History::clear);
        assert_eq!(kept(&Keeper::new(folder.vault())), []);
    }

    #[test]
    fn a_history_that_cannot_be_read_costs_nothing_of_ones_own() {
        let folder = Folder::new("damaged");
        let keeper = Keeper::new(folder.vault());
        keeper.keep(play("here", -3000.0, 50));
        keeper.flush();
        fs::create_dir_all(folder.theirs().parent().unwrap()).unwrap();
        fs::write(folder.theirs(), b"{}\nnot a play\n").unwrap();
        assert_eq!(kept(&Keeper::new(folder.vault())), pairs(&[("here", 50)]));
        // A damaged line among good ones costs itself alone.
        let mut lines = lines(&[play("there", -10.0, 60)]);
        lines.extend(b"{ half a pl");
        fs::write(folder.theirs(), lines).unwrap();
        assert_eq!(kept(&Keeper::new(folder.vault())), pairs(&[("there", 60), ("here", 50)]));
    }

    #[test]
    fn only_the_newest_plays_are_kept_of_two_long_histories() {
        let folder = Folder::new("long");
        let theirs: Vec<Play> = (0..LIMIT).map(|index| play("theirs", -100_000.0 + index as f64 * 2.0, 60)).collect();
        folder.write_theirs(&theirs);
        let ours: Vec<Play> = (0..100).map(|index| play("ours", -99_999.0 + index as f64 * 2.0, 60)).collect();
        let vault = folder.vault();
        assert!(vault.put(PLAYS, &lines(&ours)));
        let plays = kept(&Keeper::new(vault));
        assert_eq!(plays.len(), LIMIT);
        assert_eq!(plays.iter().filter(|(id, _)| id == "ours").count(), 50, "a hundred of the oldest went, every other one of them");
    }
}
