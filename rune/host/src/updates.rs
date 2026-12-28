//! Moving to a newer Tint once one is out (`Sources/Floe/Updates`). It asks at most once
//! a day, and only while the window is there to be seen: no timer runs for it. Nothing is
//! downloaded or replaced until the listener says so.
//!
//! `feed` asks and downloads. `bundle` puts the new copy in this one's place on the Mac, and
//! `program` on Windows, where Tint is a single file. This is when they do, on a thread of
//! their own. A release without the files for this system is offered by its page.
//!
//! A build is told where its releases are by `TINT_UPDATE_FEED`. One that isn't asks
//! nobody, and its window says nothing of updates.

#[cfg(target_os = "macos")]
pub mod bundle;
pub mod feed;
// Tested on the Mac as well: only the name of its archive is Windows' own.
#[cfg(any(windows, test))]
pub mod program;

use crate::computer::Computer;
use crate::vault::Vault;
use base64::prelude::{BASE64_STANDARD, Engine};
use feed::{Feed, Files, Release, Version, Web};
use rune::Waker;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, io, thread};
use tint_ui::app::{Farewell, State};
use tint_ui::stats::Calendar;
use tint_ui::updates::{Action, Activity, Offer};

/// What is known of the releases between runs, so that an offer doesn't vanish until the
/// next day's look.
pub const FILE: &str = "updates.json";

/// The public half of Tint's update key, as the Swift app has it. The private half signs each
/// release's archives (`scripts/update-signature.swift`).
pub const KEY: &str = "ND+Gp0F7mde7yKGwrDdCXOsFEXBZiLuNbHfSm/xplwQ=";

/// Between two looks of its own.
pub const DAY: f64 = 24.0 * 3600.0;
/// After one that failed, so that a computer that is offline isn't kept at it.
pub const RETRY: f64 = 3600.0;
/// Between two words about how far a download is: the bar glides over what lies between.
pub const STEP: Duration = Duration::from_millis(100);

/// Why a look or an install came to nothing. Each has words of its own in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Not every one of them can be met on every system.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Problem {
    /// No answer: offline, or the server is down.
    Unreachable,
    /// The connection went while the archive was on its way.
    Stopped,
    /// GitHub allows 60 questions an hour from one address, and this one has had them.
    Busy,
    /// An answer Tint can't read.
    Unexpected,
    /// The archive isn't signed with Tint's update key.
    BadSignature,
    /// The archive doesn't hold a working copy of this app.
    Damaged,
    /// What it holds is no newer than the copy that runs.
    NotNewer,
    /// What it holds wouldn't start on this Mac's system.
    NewerSystem,
    /// The disk is full.
    NoRoom,
    /// This copy isn't where the listener keeps it. macOS runs an app that was opened straight
    /// from Downloads from a hidden read-only folder, and Windows one that was opened from
    /// inside its zip from a passing one.
    Translocated,
    /// The folder this copy is in can't be changed by this listener.
    NotWritable,
    /// The system, or a virus scanner, stopped Tint from replacing itself.
    Refused,
}

impl Problem {
    /// Why a file or a folder couldn't be made. A full disk doesn't take an empty one either.
    pub fn writing(error: io::Error) -> Problem {
        if is_full(&error) { Problem::NoRoom } else { Problem::NotWritable }
    }

    /// What to do about it isn't the same on Windows.
    pub fn words(self, windows: bool) -> &'static str {
        match self {
            Problem::Unreachable => "GitHub can't be reached. Check the connection and try again.",
            Problem::Stopped => "The download stopped before all of it was here. Check the connection and try again.",
            Problem::Busy => "GitHub is turning questions away for now. Try again in an hour.",
            Problem::Unexpected => "GitHub's answer couldn't be read. Try again later.",
            Problem::BadSignature => "The download doesn't carry Tint's signature, so it wasn't installed.",
            Problem::Damaged => "The download is damaged, so it wasn't installed. Try again.",
            Problem::NotNewer => "The download is no newer than this copy, so it wasn't installed.",
            Problem::NewerSystem => "The new version needs a newer macOS than this Mac has, so it wasn't installed.",
            Problem::NoRoom => "There isn't enough room on the disk for the download. Free some and try again.",
            Problem::Translocated if windows => {
                "Tint can't replace itself where it is. Extract Tint.exe from the ZIP to a folder of yours, open it from there and try again."
            }
            Problem::Translocated => {
                "Tint can't replace itself where it is. Quit, move Tint to the Applications folder, open it from there and try again."
            }
            Problem::NotWritable if windows => {
                "Tint can't change the folder it's in. Move Tint.exe to another folder, or download the new version from its page."
            }
            Problem::NotWritable => {
                "Tint can't change the folder it's in. Move Tint to the Applications folder, or download the new version from its page."
            }
            Problem::Refused if windows => {
                "Windows stopped Tint from replacing itself. A virus scanner may be reading it: try again in a minute, or download the new version from its page."
            }
            Problem::Refused => {
                "macOS stopped Tint from replacing itself. Allow Tint in System Settings → Privacy & Security → App Management, then try again."
            }
        }
    }
}

fn is_full(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded)
}

/// What can put another copy of Tint in this one's place.
pub trait Install: Send + Sync {
    /// Whether it could, asked before anything is downloaded.
    fn preflight(&self) -> Result<(), Problem>;

    /// Has an archive prove that it is a newer Tint, and puts that in place. What comes back
    /// is for the end of the program, which still runs from the old copy.
    fn install(&self, archive: &Path, signature: &str) -> Result<Farewell, Problem>;

    /// As a copy opens: clears away what the one before it could not, while it still ran.
    fn tidy(&self) {}
}

/// An archive that carries a signature made with the private half of `key`. What is in one that
/// doesn't is never looked at.
fn signed(archive: &Path, signature: &str, key: &str) -> Result<Vec<u8>, Problem> {
    let key = BASE64_STANDARD.decode(key).ok().and_then(|key| key.try_into().ok()).ok_or(Problem::Damaged)?;
    let zip = fs::read(archive).map_err(|_| Problem::Damaged)?;
    rune_update::trust::verify_signature_strict(&[key], &zip, signature).map_err(|_| Problem::BadSignature)?;
    Ok(zip)
}

/// Where a build's releases are, and what can install one.
pub struct Source {
    pub version: Version,
    pub feed: Feed,
    pub installer: Option<Box<dyn Install>>,
}

impl Source {
    /// This build's own. None in one that wasn't told.
    pub fn built_in() -> Option<Source> {
        let address = option_env!("TINT_UPDATE_FEED").filter(|address| !address.is_empty())?;
        let version = Version::parse(crate::account::VERSION)?;
        #[cfg(target_os = "macos")]
        let installer = bundle::Bundle::this(version.clone()).map(|bundle| Box::new(bundle) as Box<dyn Install>);
        #[cfg(windows)]
        let installer = program::Program::this(version.clone()).map(|program| Box::new(program) as Box<dyn Install>);
        Some(Source { feed: Feed::new(address, Web::new(&version)), installer, version })
    }

    fn install(&self, files: &Files, tell: &dyn Fn(News) -> bool) -> Result<Farewell, Problem> {
        let installer = self.installer.as_ref().ok_or(Problem::NotWritable)?;
        // Before the download: no point in fetching what can't be put in place.
        installer.preflight()?;
        let scratch = Scratch::new().map_err(Problem::writing)?;
        let archive = scratch.0.join(feed::ARCHIVE);
        let signature = self.feed.signature(&files.signature)?;
        let mut said: Option<Instant> = None;
        self.feed.download(&files.archive, &archive, &mut |here, of| {
            if said.is_some_and(|at| at.elapsed() < STEP) {
                return true;
            }
            said = Some(Instant::now());
            tell(News::Arrived(here, of))
        })?;
        // The listener may be calling it off this very moment. So it waits for the window to
        // say that it is being installed: what was called off is never put in place.
        let (go, word) = mpsc::channel();
        tell(News::Downloaded(go));
        word.recv().map_err(|_| Problem::Stopped)?;
        installer.install(&archive, &signature)
    }
}

/// A folder for the download, which goes when the install is over.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Scratch> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let folder = env::temp_dir().join(format!("tint-update-{}-{now}", std::process::id()));
        fs::create_dir(&folder)?;
        Ok(Scratch(folder))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// It looks by itself.
    automatic: bool,
    /// When a look was last answered, in seconds since 1970.
    checked: Option<f64>,
    /// A release newer than the copy that was told of it.
    release: Option<Release>,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept { automatic: true, checked: None, release: None }
    }
}

enum News {
    Looked(Result<Option<Release>, Problem>),
    /// So many bytes of the archive are here, of so many.
    Arrived(u64, Option<u64>),
    /// All of it is, and is installed once this is answered.
    Downloaded(Sender<()>),
    Installed(Result<Farewell, Problem>),
}

pub struct Updates {
    computer: Arc<dyn Computer>,
    vault: Vault,
    source: Option<Arc<Source>>,
    wake: Option<Waker>,
    kept: Kept,
    /// When it last asked, answered or not.
    asked: Option<f64>,
    news: Option<Receiver<News>>,
    /// The new copy is in place: what is left to do as this one ends.
    leaving: Option<Farewell>,
}

impl Updates {
    pub fn new(vault: Vault, computer: Arc<dyn Computer>) -> Updates {
        Updates { computer, vault, source: None, wake: None, kept: Kept::default(), asked: None, news: None, leaving: None }
    }

    pub fn start(&mut self, state: &mut State, wake: Waker) {
        let Some(source) = self.computer.updates() else { return };
        self.kept = self.vault.load(FILE).unwrap_or_default();
        // An offer of the version that runs now is the update that was just installed.
        self.kept.release.take_if(|release| release.version <= source.version);
        (state.updates.on, state.updates.installs) = (true, source.installer.is_some());
        if let Some(installer) = &source.installer {
            installer.tidy();
        }
        (self.source, self.wake) = (Some(Arc::new(source)), Some(wake));
        self.show(state);
    }

    /// `now` is the time of day, in seconds since 1970, here and below.
    pub fn send(&mut self, state: &mut State, action: Action, now: f64) {
        match action {
            Action::Check => self.look(state, now),
            Action::Install => self.install(state),
            Action::Cancel => self.cancel(state),
            Action::Page => {
                if let Some(release) = &self.kept.release {
                    let (computer, page) = (self.computer.clone(), release.page.clone());
                    thread::spawn(move || computer.browse(page.as_str()));
                }
            }
            Action::Automatic(on) => {
                self.kept.automatic = on;
                self.keep(state);
            }
        }
    }

    /// Takes in what came back, and looks by itself when that is due. True when something
    /// a view reads changed.
    pub fn poll(&mut self, state: &mut State, now: f64) -> bool {
        let mut changed = false;
        while let Some(news) = self.hear(state.updates.activity) {
            changed |= self.take_in(state, news, now);
        }
        if self.is_due(state, now) {
            self.look(state, now);
            changed = true;
        }
        changed
    }

    /// Ends a download with nobody left to hear of it: its thread stops at the next piece and
    /// takes its folder with it. What is being put in place already is not to be stopped.
    pub fn cancel(&mut self, state: &mut State) {
        if state.updates.activity == Activity::Downloading {
            (self.news, state.updates.activity) = (None, Activity::Idle);
        }
    }

    /// As the program ends, and only just before: it still runs from the old copy. What comes back waits
    /// for a new one that is being put in place. On Windows no file has Tint's name for a part of that.
    pub fn quit(&mut self, state: &State) -> Option<Farewell> {
        if let Some(clear) = self.leaving.take() {
            clear();
        }
        let news = self.news.take().filter(|_| state.updates.activity == Activity::Installing)?;
        Some(Box::new(move || {
            if let Ok(News::Installed(Ok(clear))) = news.recv() {
                clear();
            }
        }))
    }

    fn is_due(&self, state: &State, now: f64) -> bool {
        // Either way round: a clock that was years ahead for a day mustn't stop it for years.
        let within = |at: Option<f64>, time: f64| at.is_some_and(|at| (now - at).abs() < time);
        let asks = self.source.is_some() && self.kept.automatic && state.visible && state.updates.activity == Activity::Idle;
        asks && !within(self.kept.checked, DAY) && !within(self.asked, RETRY)
    }

    fn look(&mut self, state: &mut State, now: f64) {
        if self.begin(state, Activity::Checking, |source, tell| _ = tell(News::Looked(source.feed.latest()))) {
            self.asked = Some(now);
        }
    }

    fn install(&mut self, state: &mut State) {
        let installs = state.updates.offer.as_ref().is_some_and(|offer| offer.installs);
        let files = self.kept.release.as_ref().filter(|_| installs).and_then(|release| release.files.clone());
        let Some(files) = files else { return };
        let begun = self.begin(state, Activity::Downloading, move |source, tell| {
            tell(News::Installed(source.install(&files, tell)));
        });
        if begun {
            state.updates.progress.clear();
        }
    }

    /// Starts one thing on a thread of its own, unless another still goes on or the new
    /// copy is in place already. What it tells is answered with whether anybody heard.
    fn begin<W>(&mut self, state: &mut State, activity: Activity, work: W) -> bool
    where
        W: FnOnce(&Source, &dyn Fn(News) -> bool) + Send + 'static,
    {
        let (Some(source), Some(wake)) = (self.source.clone(), self.wake.clone()) else { return false };
        if state.updates.activity != Activity::Idle {
            return false;
        }
        (state.updates.activity, state.updates.problem) = (activity, None);
        let (sender, news) = mpsc::channel();
        self.news = Some(news);
        thread::spawn(move || {
            work(&source, &|news| {
                let heard = sender.send(news).is_ok();
                if heard {
                    wake();
                }
                heard
            });
        });
        true
    }

    fn hear(&mut self, activity: Activity) -> Option<News> {
        let news = match self.news.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(news) => news,
            // Its thread ended without a word.
            Err(TryRecvError::Disconnected) if activity == Activity::Checking => News::Looked(Err(Problem::Unexpected)),
            Err(TryRecvError::Disconnected) => News::Installed(Err(Problem::Damaged)),
        };
        if !matches!(news, News::Arrived(..) | News::Downloaded(_)) {
            self.news = None;
        }
        Some(news)
    }

    /// True when a view has to be built for it.
    fn take_in(&mut self, state: &mut State, news: News, now: f64) -> bool {
        state.updates.activity = match news {
            News::Arrived(here, of) => {
                state.updates.progress.set(here, of);
                return false;
            }
            News::Downloaded(go) => {
                // Nobody waits for it where its thread is gone, which is heard next.
                let _ = go.send(());
                Activity::Installing
            }
            News::Installed(Ok(clear)) => {
                self.leaving = Some(clear);
                Activity::Reopening
            }
            News::Looked(Ok(latest)) => {
                let newer = |latest: &Release| self.source.as_ref().is_some_and(|source| latest.version > source.version);
                self.kept.release = latest.filter(newer);
                self.kept.checked = Some(now);
                self.keep(state);
                Activity::Idle
            }
            News::Looked(Err(problem)) | News::Installed(Err(problem)) => {
                state.updates.problem = Some(problem.words(cfg!(windows)).into());
                Activity::Idle
            }
        };
        true
    }

    fn keep(&self, state: &mut State) {
        self.vault.save_later(FILE, &self.kept);
        self.show(state);
    }

    fn show(&self, state: &mut State) {
        let can = state.updates.installs;
        state.updates.automatic = self.kept.automatic;
        state.updates.checked = self.kept.checked.map(|at| (at, Calendar::local()));
        state.updates.offer = self.kept.release.as_ref().map(|release| Offer {
            version: release.version.to_string(),
            installs: can && release.files.is_some(),
        });
    }
}
