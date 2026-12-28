//! Where Tint's Soloist comes from. Spotify allows nobody to hand it on, so none comes with Tint: each copy
//! downloads it from Spotify's own server once songs are to play on this computer, and asks there every day for
//! a newer one, since a build runs for 90 days only.
//!
//! That server names no version, only a tag that is another for every build. What it sends is let in once it
//! has shown Spotify's signature and that it starts here, and waits beside the one there is until that has
//! ended: `ready` is asked for the program before each start.

use super::signed;
use crate::updates::feed::{Transport, Web, save};
use crate::updates::{DAY, Problem, RETRY};
use crate::vault::{Vault, stash};
use rune::Waker;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{fs, io, thread};
use tint_ui::app::State;
use tint_ui::model::Stage;

/// The newest build for this system (developer.spotify.com, "Downloads and updates"). For a Mac with an Intel
/// processor there is none, nor is there a Tint.
const ADDRESS: &str = if cfg!(windows) {
    "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip"
} else {
    "https://soloist-builds.spotifycdn.com/soloist_release_osx_arm64.tar.gz"
};

/// What Spotify's archive calls the program, and the name of a newer one that waits for it to end. Windows'
/// firewall asks about a program once, by its path, so that never changes.
const PROGRAM: &str = if cfg!(windows) { "soloist.exe" } else { "soloist" };
const NEXT: &str = if cfg!(windows) { "soloist-next.exe" } else { "soloist-next" };

/// What is known of the one here, beside it: another computer of the listener's may have another.
const FILE: &str = "soloist.json";

/// How long Soloist has to say which it is. The first time a Mac runs a program it looks
/// through all of it first.
const PATIENCE: Duration = Duration::from_secs(10);

/// Who has the builds, and what tells a good one.
pub struct Source {
    pub transport: Box<dyn Transport>,
    /// Whether a program is Spotify's own.
    pub trusts: fn(&Path) -> bool,
    /// Which one it says it is, once it was started here.
    pub says: fn(&Path) -> Option<String>,
}

impl Source {
    pub fn spotify() -> Source {
        Source { transport: Box::new(Web::new(crate::account::VERSION)), trusts: signed::by_spotify, says: version }
    }
}

/// The newest build that is here.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// When Spotify last said which is the newest, in seconds since 1970.
    checked: Option<f64>,
    tag: Option<String>,
    version: Option<String>,
}

struct Known {
    kept: Kept,
    /// When Spotify was last asked, answered or not.
    asked: Option<f64>,
}

pub struct Supply {
    /// With all else that can be had again: on Windows that doesn't travel with the listener's profile. Its login does.
    folder: Option<PathBuf>,
    source: Option<Source>,
    /// Held for as long as Spotify is asked, so that one asks at a time: what began as the page to set this up
    /// opened may still be going on when the listener has their key.
    known: Mutex<Known>,
    /// A build is on its way here.
    fetching: AtomicBool,
}

impl Supply {
    /// Reads a small file. With no source nobody is asked.
    pub fn new(vault: &Vault, source: Option<Source>) -> Supply {
        let folder = vault.cache("Soloist");
        let kept = folder.as_ref().and_then(|folder| fs::read(folder.join(FILE)).ok());
        let kept = kept.and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default();
        Supply { folder, source, known: Mutex::new(Known { kept, asked: None }), fetching: AtomicBool::new(false) }
    }

    fn turn(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn folder(&self) -> Result<&Path, Problem> {
        self.folder.as_deref().ok_or(Problem::NotWritable)
    }

    /// The program to start, now that none runs. It is downloaded first where there is none, or where the one there
    /// is `expired` and no newer one is waiting. `now` is the time of day, in seconds since 1970, here and below.
    pub fn ready(&self, expired: bool, now: f64, wake: &Waker) -> Result<PathBuf, Problem> {
        let mut known = self.turn();
        let folder = self.folder()?;
        let (program, next) = (folder.join(PROGRAM), folder.join(NEXT));
        let settle = || moved(&next, &program).is_ok();
        if settle() || !expired && program.is_file() {
            return Ok(program);
        }
        // Where one waits, all that is missing is that the old one, or a virus scanner, lets go.
        if !next.is_file() {
            let had = known.kept.version.clone();
            // The same one under another tag would be past its days as well, and be downloaded for ever.
            if !self.fetch(&mut known, now, wake)? || expired && known.kept.version == had {
                return Err(Problem::NotNewer);
            }
        }
        if settle() { Ok(program) } else { Err(Problem::Refused) }
    }

    /// For every frame of the window: says what is known, and has Spotify asked for a newer one when that is due.
    /// Somebody whose songs don't play here is never asked for anything. True when something a view reads changed.
    pub fn follow(self: &Arc<Supply>, state: &mut State, now: f64, wake: &Waker) -> bool {
        let fetching = self.fetching.load(Ordering::Acquire);
        let mut changed = std::mem::replace(&mut state.engine.fetching, fetching) != fetching;
        let Ok(mut known) = self.known.try_lock() else { return changed };
        if state.engine.found != known.kept.version {
            state.engine.found.clone_from(&known.kept.version);
            changed = true;
        }
        // With the page that sets it up open it is soon needed, and is here by the time the listener has their key.
        let used = state.welcome.here || matches!(state.engine.stage, Stage::Ready | Stage::Pairing(_) | Stage::Failed(_));
        // Either way round: a clock that was years ahead for a day mustn't stop it for years.
        let within = |at: Option<f64>, time: f64| at.is_some_and(|at| (now - at).abs() < time);
        if used && self.source.is_some() && !within(known.kept.checked, DAY) && !within(known.asked, RETRY) {
            known.asked = Some(now);
            let (this, wake) = (self.clone(), wake.clone());
            thread::spawn(move || {
                // Whatever came of it: songs play with the one that is here, and `ready` says so where there is none.
                let _ = this.fetch(&mut this.turn(), now, &wake);
                wake();
            });
        }
        changed
    }

    /// Has the newest build wait beside the program. False when that is here already.
    fn fetch(&self, known: &mut Known, now: f64, wake: &Waker) -> Result<bool, Problem> {
        known.asked = Some(now);
        let source = self.source.as_ref().ok_or(Problem::Unreachable)?;
        let folder = self.folder()?;
        let reply = source.transport.open(ADDRESS, "*/*").map_err(|_| Problem::Unreachable)?;
        if reply.status != 200 {
            return Err(Problem::Unreachable);
        }
        // The server sends all of it whatever it is told of the one that is here, and stops when nobody reads on.
        let here = [PROGRAM, NEXT].iter().any(|name| folder.join(name).is_file());
        let mut newer = Ok(!here || reply.tag.is_none() || reply.tag != known.kept.tag);
        if newer == Ok(true) {
            self.fetching.store(true, Ordering::Release);
            wake();
            let tag = reply.tag.clone();
            // On the disk it is to stay on, where it takes its place in one step.
            let work = folder.join("work");
            let brought = bring(source, |archive| save(reply, archive, &mut |_, _| true), &work, &folder.join(NEXT));
            let _ = fs::remove_dir_all(&work);
            self.fetching.store(false, Ordering::Release);
            match brought {
                Ok(version) => (known.kept.version, known.kept.tag) = (Some(version), tag),
                Err(problem) => newer = Err(problem),
            }
        }
        // One that can't be let in here was an answer too: an hour later it would be the same eleven megabytes.
        if matches!(newer, Ok(_) | Err(Problem::Damaged)) {
            known.kept.checked = Some(now);
            // Lost, it costs a download.
            let _ = serde_json::to_vec_pretty(&known.kept).map(|kept| stash(folder, FILE, &kept));
        }
        newer
    }
}

/// Unpacks what `download` saves, and puts the program in there at `place` once it has proved itself. Says which it is.
fn bring(source: &Source, download: impl FnOnce(&Path) -> Result<(), Problem>, work: &Path, place: &Path) -> Result<String, Problem> {
    // One that was cut short, as Tint was closed, left its own.
    let _ = fs::remove_dir_all(work);
    fs::create_dir_all(work).map_err(Problem::writing)?;
    let (archive, program) = (work.join("archive"), work.join(PROGRAM));
    download(&archive)?;
    unpack(&archive, work)?;
    let version = Some(&program).filter(|program| (source.trusts)(program)).and_then(|program| (source.says)(program));
    let version = version.ok_or(Problem::Damaged)?;
    moved(&program, place).map_err(Problem::writing)?;
    Ok(version)
}

/// Takes the program out of Spotify's archive into `folder`, and has all of it on the disk: a computer that went off
/// once it had its name would be left with half a player, and nobody could tell Tint to get another.
#[cfg(target_os = "macos")]
fn unpack(archive: &Path, folder: &Path) -> Result<(), Problem> {
    crate::updates::bundle::unpacked(Command::new("/usr/bin/tar").arg("-xzf").arg(archive).arg("-C").arg(folder))?;
    fs::File::open(folder.join(PROGRAM)).and_then(|program| program.sync_all()).map_err(|_| Problem::Damaged)
}

#[cfg(windows)]
fn unpack(archive: &Path, folder: &Path) -> Result<(), Problem> {
    let zip = fs::read(archive).map_err(|_| Problem::Damaged)?;
    let program = crate::updates::program::unpacked(&zip, PROGRAM).ok_or(Problem::Damaged)?;
    crate::updates::program::written(&folder.join(PROGRAM), &program)
}

fn moved(from: &Path, to: &Path) -> io::Result<()> {
    // A virus scanner reads every program that is new.
    #[cfg(windows)]
    return crate::updates::program::patiently(|| fs::rename(from, to));
    #[cfg(not(windows))]
    fs::rename(from, to)
}

/// What to tell the listener where there is no player to start.
pub fn words(problem: Problem) -> &'static str {
    match problem {
        Problem::NoRoom | Problem::Damaged => problem.words(cfg!(windows)),
        Problem::NotNewer => "Spotify has no newer player yet. Try again later.",
        // The folder is Tint's own: little else could have kept it from there.
        Problem::NotWritable | Problem::Refused => "Spotify's player couldn't be saved. A virus scanner may be reading it: try again in a minute.",
        _ => "Spotify's player couldn't be downloaded. Check the connection and try again.",
    }
}

/// Which one a program says it is. None for one that doesn't start here.
fn version(program: &Path) -> Option<String> {
    let mut ask = Command::new(program);
    ask.arg("--version");
    // A program without a window would open a console for this one.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut ask, 0x0800_0000);
    number(&first_words(ask, PATIENCE)?)
}

/// Out of "soloist 2.1.1.16 build 1798221707 (20261225) …". Should they write it another way, it has said something still.
fn number(said: &str) -> Option<String> {
    let mut words = said.split_whitespace();
    let first = words.clone().next()?;
    Some(words.find(|word| word.starts_with(|letter: char| letter.is_ascii_digit())).unwrap_or(first).to_owned())
}

/// What a program says of itself. One that hasn't by then is ended.
fn first_words(mut ask: Command, patience: Duration) -> Option<String> {
    use std::io::Read;
    let mut asked = ask.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut from = asked.stdout.take()?;
    let (sender, heard) = mpsc::channel();
    thread::spawn(move || {
        let mut said = Vec::new();
        let _ = from.read_to_end(&mut said);
        let _ = sender.send(said);
    });
    let said = heard.recv_timeout(patience);
    let _ = asked.kill();
    let _ = asked.wait();
    Some(String::from_utf8_lossy(&said.ok()?).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_connection_did_is_blamed_on_the_connection() {
        let blamed = |problem| words(problem).contains("connection");
        assert!([Problem::Unreachable, Problem::Stopped].into_iter().all(blamed));
        let others = [Problem::NoRoom, Problem::Damaged, Problem::NotNewer, Problem::NotWritable, Problem::Refused];
        assert_eq!(others.into_iter().find(|&problem| blamed(problem)), None);
    }

    #[test]
    fn a_program_is_known_by_the_number_it_says() {
        assert_eq!(number("soloist 2.1.1.16 build 1798221707 (20261225) (gf827bc67b2)\n").as_deref(), Some("2.1.1.16"));
        assert_eq!(number("Soloist (made up)\n").as_deref(), Some("Soloist"));
        assert_eq!(number(" \n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_never_answers_is_not_waited_for() {
        let script = |script| {
            let mut ask = Command::new("/bin/sh");
            ask.args(["-c", script]);
            ask
        };
        let long = Duration::from_secs(60);
        assert_eq!(first_words(script("echo soloist 1.4.2; echo more"), long).as_deref(), Some("soloist 1.4.2\nmore\n"));
        assert_eq!(first_words(script("exit 3"), long).as_deref(), Some(""));
        let began = std::time::Instant::now();
        assert_eq!(first_words(script("exec sleep 60"), Duration::from_millis(100)), None);
        assert!(began.elapsed() < Duration::from_secs(30));
    }
}
