//! What was found out about how loud the parts of songs are (`tint_ui::relief`), kept from one
//! listening to the next: two kilobytes for each song heard here, each in a file of its own.
//!
//! All of it happens on one thread, in the order the songs came on. What is new about the last one
//! is away before the next one's is looked for, and that may be the same song.

use crate::vault::Vault;
use crate::youtube::UNNAMED;
use rune::Waker;
use std::fs::{self, File};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime};
use tint_ui::app::State;
use tint_ui::relief::{Relief, SharedRelief};

const FOLDER: &str = "reliefs";
/// How many songs are remembered: more than two hundred hours of music, in 16 MB of the disk.
const MOST: usize = 4_000;
/// How many are written before they are counted again.
const COUNTED: usize = 50;

/// How long the end of the program waits for the last one.
const LAST: Duration = Duration::from_secs(2);

enum Job {
    /// Another song is on, or none.
    Open(Option<String>),
    /// The program ends.
    Close(Sender<()>),
}

pub struct Reliefs {
    vault: Vault,
    /// The thread that reads and writes, started by the first song. It ends with this.
    desk: Option<Sender<Job>>,
    /// The song that was looked up last.
    song: Option<String>,
}

impl Reliefs {
    pub fn new(vault: Vault) -> Reliefs {
        Reliefs { vault, desk: None, song: None }
    }

    /// Looks up what is known of the song that is on. To be called at every poll.
    pub fn follow(&mut self, state: &State, wake: Option<&Waker>) {
        // The site doesn't always say which of its songs it plays.
        let song = state.player.track.as_ref().map(|track| track.uri.as_str()).filter(|uri| *uri != UNNAMED);
        if song == self.song.as_deref() {
            return;
        }
        self.song = song.map(str::to_owned);
        let Some(wake) = wake.filter(|_| self.vault.is_open()) else {
            // There is nothing to look in, and the song can be listened to all the same.
            state.relief.open(self.song.clone(), Relief::default());
            return;
        };
        let desk = self.desk.get_or_insert_with(|| {
            let (jobs, asked) = mpsc::channel();
            let (vault, shared, wake) = (self.vault.clone(), state.relief.clone(), wake.clone());
            thread::spawn(move || keep(&vault, &shared, &asked, &wake));
            jobs
        });
        let _ = desk.send(Job::Open(self.song.clone()));
    }

    /// Puts away what is new about the song that is on, and waits for that.
    pub fn close(&mut self) {
        let Some(desk) = self.desk.take() else { return };
        let (done, finished) = mpsc::channel();
        if desk.send(Job::Close(done)).is_ok() {
            let _ = finished.recv_timeout(LAST);
        }
    }
}

fn keep(vault: &Vault, shared: &SharedRelief, asked: &Receiver<Job>, wake: &Waker) {
    // As if as many had been written in earlier runs, so that the first one has them counted.
    let mut written = COUNTED;
    let mut put = |new: Option<(String, Relief)>| {
        let Some((song, relief)) = new else { return };
        if !vault.put(&name(&song), &relief.to_bytes()) {
            return;
        }
        written += 1;
        if written > COUNTED
            && let Some(folder) = vault.path(FOLDER)
        {
            written = 0;
            thin_out(&folder, MOST);
        }
    };
    for job in asked {
        match job {
            Job::Open(song) => {
                let known = song.as_deref().and_then(|song| look_up(vault, song));
                put(shared.open(song, known.unwrap_or_default()));
                wake();
            }
            Job::Close(done) => {
                put(shared.news());
                let _ = done.send(());
            }
        }
    }
}

fn look_up(vault: &Vault, song: &str) -> Option<Relief> {
    let name = name(song);
    let relief = Relief::from_bytes(&vault.get(&name)?)?;
    // Those that nobody hears any more go first.
    let _ = File::options().write(true).open(vault.path(&name)?).and_then(|file| file.set_modified(SystemTime::now()));
    Some(relief)
}

/// An address has signs in it that a file's name can't have, and says what was listened to.
fn name(song: &str) -> String {
    let hash = song.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{FOLDER}/{hash:016x}")
}

/// Removes the ones not heard for the longest time, until there are no more than `most`.
fn thin_out(folder: &Path, most: usize) {
    let Ok(files) = fs::read_dir(folder) else { return };
    let mut files: Vec<_> = files.filter_map(|file| file.ok()).filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path()))).collect();
    files.sort_unstable();
    let over = files.len().saturating_sub(most);
    for (_, file) in &files[..over] {
        let _ = fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;
    use tint_ui::model::Track;
    use tint_ui::relief::STEPS;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("tint-rune-relief-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Folder(folder)
        }

        fn vault(&self) -> Vault {
            Vault::at(self.0.join("Rune"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn track(uri: &str) -> Track {
        Track {
            uri: uri.into(),
            name: "Song".into(),
            artists: Vec::new(),
            album: None,
            duration_ms: 200_000.0,
            explicit: false,
            art: None,
            playable: true,
        }
    }

    /// The interface's side of it, and how often it was woken.
    struct Bench {
        reliefs: Reliefs,
        state: State,
        wake: Waker,
        woken: Arc<AtomicUsize>,
    }

    impl Bench {
        fn new(vault: Vault) -> Bench {
            let woken = Arc::new(AtomicUsize::new(0));
            let count = woken.clone();
            let wake: Waker = Arc::new(move || _ = count.fetch_add(1, Ordering::SeqCst));
            Bench { reliefs: Reliefs::new(vault), state: State::default(), wake, woken }
        }

        /// Another song comes on, and what is known of it is there.
        fn play(&mut self, uri: Option<&str>) {
            let before = self.woken.load(Ordering::SeqCst);
            self.state.player.track = uri.map(track);
            self.reliefs.follow(&self.state, Some(&self.wake));
            let began = Instant::now();
            while self.reliefs.vault.is_open() && self.woken.load(Ordering::SeqCst) == before {
                assert!(began.elapsed() < Duration::from_secs(10), "nobody answers");
                thread::sleep(Duration::from_millis(1));
            }
        }

        /// The song is heard from one share of it to another, as loud as this.
        fn hear(&self, uri: &str, from: f64, to: f64, loud: f32) {
            let steps = (from * STEPS as f64) as usize..(to * STEPS as f64) as usize;
            self.state.relief.add(uri, |relief| steps.fold(false, |new, step| new | relief.write(step, [loud; 3])));
        }

        fn lacks(&self, uri: &str, from: f64) -> bool {
            self.state.relief.lacks(uri, from * 200_000.0, 200_000.0)
        }
    }

    const A: &str = "spotify:track:a";
    const B: &str = "ytmusic:track:b";

    #[test]
    fn what_was_heard_of_a_song_is_there_when_it_comes_on_again() {
        let folder = Folder::new("again");
        let mut bench = Bench::new(folder.vault());
        bench.play(Some(A));
        assert!(bench.lacks(A, 0.0), "a song never heard");
        bench.hear(A, 0.0, 0.5, -20.0);
        // From one to the next and straight back: the first is away before it is looked for.
        bench.play(Some(B));
        assert!(bench.lacks(B, 0.0));
        bench.hear(B, 0.0, 1.0, -30.0);
        bench.play(Some(A));
        bench.hear(A, 0.5, 1.0, -10.0);
        assert!(!bench.lacks(A, 0.0) && !bench.lacks(B, 0.0));
        // The program ends in the middle of it.
        bench.reliefs.close();
        let mut bench = Bench::new(folder.vault());
        bench.play(Some(A));
        assert!(!bench.lacks(A, 0.0), "the half that was heard last is lost");
        bench.play(None);
        bench.play(Some(B));
        assert!(!bench.lacks(B, 0.0));
        // Nothing says what the files are of.
        let files: Vec<_> = fs::read_dir(folder.vault().path(FOLDER).unwrap()).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        assert!(files.len() == 2 && files.iter().all(|file| file.len() == 16), "{files:?}");
    }

    #[test]
    fn a_song_is_looked_up_once_and_one_without_an_address_never() {
        let folder = Folder::new("once");
        let mut bench = Bench::new(folder.vault());
        bench.play(Some(A));
        (0..5).for_each(|_| bench.reliefs.follow(&bench.state, Some(&bench.wake)));
        // Whatever the site plays there is not one song.
        bench.play(Some(UNNAMED));
        assert_eq!(bench.woken.load(Ordering::SeqCst), 2);
        bench.hear(UNNAMED, 0.0, 1.0, -20.0);
        bench.play(Some(A));
        assert!(!folder.vault().path(FOLDER).unwrap().exists(), "there was nothing to keep");
    }

    #[test]
    fn with_nowhere_to_keep_it_a_song_is_known_while_it_is_on() {
        let mut bench = Bench::new(Vault::default());
        bench.play(Some(A));
        bench.hear(A, 0.0, 1.0, -20.0);
        assert!(!bench.lacks(A, 0.0));
        bench.play(Some(B));
        bench.play(Some(A));
        assert!(bench.lacks(A, 0.0) && bench.reliefs.desk.is_none());
        bench.reliefs.close();
    }

    #[test]
    fn a_file_that_makes_no_sense_is_a_song_never_heard() {
        let folder = Folder::new("sense");
        assert!(folder.vault().put(&name(A), b"not a relief"));
        let mut bench = Bench::new(folder.vault());
        bench.play(Some(A));
        assert!(bench.lacks(A, 0.0));
        bench.hear(A, 0.0, 1.0, -20.0);
        bench.reliefs.close();
        let mut bench = Bench::new(folder.vault());
        bench.play(Some(A));
        assert!(!bench.lacks(A, 0.0));
    }

    #[test]
    fn those_not_heard_for_the_longest_time_go_first() {
        let folder = Folder::new("many");
        let (vault, bytes) = (folder.vault(), Relief::of(|_| Some([-20.0; 3])).to_bytes());
        let songs: Vec<String> = (0..12).map(|song| format!("spotify:track:{song}")).collect();
        for (age, song) in songs.iter().enumerate() {
            assert!(vault.put(&name(song), &bytes));
            let file = File::options().write(true).open(vault.path(&name(song)).unwrap()).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(3_600 * (age as u64 + 1))).unwrap();
        }
        // The oldest is heard once more.
        assert!(look_up(&vault, &songs[11]).is_some());
        thin_out(&vault.path(FOLDER).unwrap(), 5);
        let left: Vec<usize> = (0..12).filter(|song| vault.get(&name(&songs[*song])).is_some()).collect();
        assert_eq!(left, [0, 1, 2, 3, 11]);
    }
}
