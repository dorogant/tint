//! What Tint asks of the rest of the computer: which Soloist is on it, Homebrew
//! to get one, a browser to show a page. Each of these runs a program, so each
//! runs on a thread of its own and comes back through `poll`. Its sound is
//! `sound`'s, what it shows of the song that is on `media`'s, and a newer Tint
//! `updates`'. A test, and a window opened to be photographed, is given a computer
//! with nothing on it.

use crate::engine;
use crate::lamps::{self, Lamps};
use crate::media::{self, Keys, Panel};
use crate::sound::{self, Desk};
use crate::updates::Source;
use rune::Waker;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;
use tint_artwork::{Fetch, HttpFetcher};
use tint_ui::model::{Engine, Link};

/// Every one of these may take as long as a program does, or the network. Never
/// call them on the interface's thread, but for the last four.
pub trait Computer: Send + Sync {
    /// The Soloist here: what it says of itself, or where it is when it says nothing.
    fn soloist(&self, _named: Option<PathBuf>) -> Option<String> {
        None
    }

    fn homebrew(&self) -> bool {
        false
    }

    /// Has Homebrew install Soloist, or bring the one it installed up to date.
    fn install(&self, _upgrade: bool) -> Result<(), String> {
        Err("Homebrew was not found. Install Spotify Soloist from developer.spotify.com.".into())
    }

    /// Shows a page in the listener's browser. False when it couldn't.
    fn browse(&self, _address: &str) -> bool {
        false
    }

    /// The file at an address.
    fn fetch(&self, _address: &str) -> Option<Vec<u8>> {
        None
    }

    /// The computer's sound, to hear what plays and to shape it.
    fn desk(&self) -> Option<Box<dyn Desk>> {
        None
    }

    /// Where the computer shows the song that is on. It hands its keys to `keys`.
    fn panel(&self, _keys: Keys) -> Option<Box<dyn Panel>> {
        None
    }

    /// The keyboard's lights. `wake` is for when it is known whether there are any.
    fn lamps(&self, _wake: Waker) -> Option<Box<dyn Lamps>> {
        None
    }

    /// Where this copy of Tint finds a newer one, and what can put that in its place.
    fn updates(&self) -> Option<Source> {
        None
    }
}

/// A computer with nothing on it.
pub struct Bare;

impl Computer for Bare {}

/// The one Tint runs on.
pub struct This;

const BREW: [&str; 2] = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"];

/// How long Soloist has to say which it is. The first time a Mac runs a program it looks
/// through all of it first.
const PATIENCE: Duration = Duration::from_secs(10);

fn brew() -> Option<&'static Path> {
    BREW.into_iter().map(Path::new).find(|path| path.is_file())
}

impl Computer for This {
    fn soloist(&self, named: Option<PathBuf>) -> Option<String> {
        let binary = engine::binary(named)?;
        let mut ask = Command::new(&binary);
        ask.arg("--version");
        // A program without a window would open a console for this one.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut ask, 0x0800_0000);
        Some(first_words(ask, PATIENCE).unwrap_or_else(|| binary.display().to_string()))
    }

    fn homebrew(&self) -> bool {
        brew().is_some()
    }

    fn install(&self, upgrade: bool) -> Result<(), String> {
        let Some(brew) = brew() else { return Bare.install(upgrade) };
        let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into());
        // An app started from the Dock has a PATH without Homebrew's own tools.
        let done = Command::new(brew)
            .args([if upgrade { "upgrade" } else { "install" }, "--cask", "spotify-soloist"])
            .env("PATH", format!("/opt/homebrew/bin:/usr/local/bin:{path}"))
            .stdin(Stdio::null())
            .output()
            .map_err(|error| error.to_string())?;
        if done.status.success() { Ok(()) } else { Err(last_words(&[done.stdout, done.stderr].concat())) }
    }

    fn browse(&self, address: &str) -> bool {
        // A page of System Settings. `webbrowser` would hand it to the browser, whatever it is an address of.
        #[cfg(target_os = "macos")]
        if !address.starts_with("https:") {
            return Command::new("/usr/bin/open").arg(address).status().is_ok_and(|done| done.success());
        }
        webbrowser::open(address).is_ok()
    }

    fn fetch(&self, address: &str) -> Option<Vec<u8>> {
        HttpFetcher::new().fetch(address).ok()
    }

    fn desk(&self) -> Option<Box<dyn Desk>> {
        sound::this_computer()
    }

    fn panel(&self, keys: Keys) -> Option<Box<dyn Panel>> {
        media::this_computer(keys)
    }

    fn lamps(&self, wake: Waker) -> Option<Box<dyn Lamps>> {
        lamps::this_computer(wake)
    }

    fn updates(&self) -> Option<Source> {
        Source::built_in()
    }
}

/// Brings a Tint that already runs to the front, from wherever it is by now: it may have been
/// moved to Applications since it was opened.
#[cfg(target_os = "macos")]
pub fn show(process: u32) {
    // Tint.app/Contents/MacOS/Tint. A program that isn't in an app would open in Terminal.
    let program = program(process);
    let app = program.as_ref().and_then(|program| program.ancestors().nth(3));
    if let Some(app) = app.filter(|app| app.extension().is_some_and(|extension| extension == "app")) {
        let _ = Command::new("/usr/bin/open").arg(app).status();
    }
}

/// Where the file a process runs is now.
#[cfg(target_os = "macos")]
fn program(process: u32) -> Option<PathBuf> {
    let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: at most as many bytes as `path` has are written to it, and how many is returned.
    let length = unsafe { libc::proc_pidpath(process.try_into().ok()?, path.as_mut_ptr().cast(), path.len() as u32) };
    path.truncate(usize::try_from(length).ok().filter(|length| *length > 0)?);
    Some(std::ffi::OsString::from(String::from_utf8(path).ok()?).into())
}

/// What a program says of itself. One that hasn't by then is ended: the page that asked can do
/// nothing until it has an answer.
fn first_words(mut ask: Command, patience: Duration) -> Option<String> {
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
    first_line(&said.ok()?)
}

fn first_line(said: &[u8]) -> Option<String> {
    let said = String::from_utf8_lossy(said);
    said.lines().map(str::trim).find(|line| !line.is_empty()).map(|line| line.chars().take(80).collect())
}

/// The end of what a failed install printed, where the reason is.
fn last_words(said: &[u8]) -> String {
    let said = String::from_utf8_lossy(said);
    let lines: Vec<&str> = said.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let end = lines[lines.len().saturating_sub(3)..].join(" ");
    if end.is_empty() { "Homebrew couldn't install Spotify Soloist.".into() } else { end }
}

fn address(link: Link) -> &'static str {
    match link {
        Link::SoloistDownloads => "https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates",
        Link::SpotifyDashboard => "https://developer.spotify.com/dashboard",
        Link::AboutSoloist => "https://developer.spotify.com/documentation/soloist",
        Link::AboutLyrics => "https://lrclib.net",
        Link::AboutEqualizer => "https://github.com/Davidonchik/rustify",
        // "Screen & System Audio Recording", at the apps that may record sound.
        Link::Hearing => "x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture",
    }
}

/// What was asked of the computer and has not come back.
pub struct Errands {
    pub computer: Arc<dyn Computer>,
    looking: Option<Receiver<(Option<String>, bool)>>,
    installing: Option<Receiver<Result<(), String>>>,
}

/// Something came back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Looked,
    Installed,
    /// The install failed; `Engine::trouble` says why.
    Refused,
}

impl Errands {
    pub fn new(computer: Arc<dyn Computer>) -> Errands {
        Errands { computer, looking: None, installing: None }
    }

    fn run<T: Send + 'static>(&self, wake: &Waker, work: impl FnOnce(&dyn Computer) -> T + Send + 'static) -> Receiver<T> {
        let (sender, answer) = mpsc::channel();
        let (computer, wake) = (self.computer.clone(), wake.clone());
        thread::spawn(move || {
            if sender.send(work(&*computer)).is_ok() {
                wake();
            }
        });
        answer
    }

    pub fn look(&mut self, named: Option<PathBuf>, engine: &mut Engine, wake: &Waker) {
        engine.looking = true;
        self.looking = Some(self.run(wake, |computer| (computer.soloist(named), computer.homebrew())));
    }

    pub fn install(&mut self, engine: &mut Engine, wake: &Waker) {
        if self.installing.is_some() {
            return;
        }
        let upgrade = engine.found.is_some();
        (engine.installing, engine.trouble) = (true, None);
        self.installing = Some(self.run(wake, move |computer| computer.install(upgrade)));
    }

    pub fn open(&self, link: Link) {
        let computer = self.computer.clone();
        thread::spawn(move || computer.browse(address(link)));
    }

    /// Takes in what came back, one thing at a time.
    pub fn poll(&mut self, engine: &mut Engine) -> Option<News> {
        if let Some(installed) = take(&mut self.installing) {
            engine.installing = false;
            engine.trouble = installed.unwrap_or_else(|| Err("Homebrew couldn't install Spotify Soloist.".into())).err();
            return Some(if engine.trouble.is_none() { News::Installed } else { News::Refused });
        }
        let (found, homebrew) = take(&mut self.looking)?.unwrap_or_default();
        (engine.found, engine.homebrew, engine.looking) = (found, homebrew, false);
        Some(News::Looked)
    }
}

/// None while there is nothing yet. `Some(None)` when its thread ended without a word.
fn take<T>(waiting: &mut Option<Receiver<T>>) -> Option<Option<T>> {
    let answer = match waiting.as_ref()?.try_recv() {
        Err(TryRecvError::Empty) => return None,
        answer => answer.ok(),
    };
    *waiting = None;
    Some(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_the_first_thing_said_and_a_failure_the_last() {
        assert_eq!(first_line(b"\n  soloist 1.4.2 (made up)\nmore\n").as_deref(), Some("soloist 1.4.2 (made up)"));
        assert_eq!(first_line(b" \n"), None);
        assert_eq!(last_words(b"==> Downloading\n\n==> Failed\nError: one\nError: two\n"), "==> Failed Error: one Error: two");
        assert_eq!(last_words(b""), "Homebrew couldn't install Spotify Soloist.");
    }

    /// Only ever this process, and one there can't be: `show` itself opens an app.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_running_program_is_found_by_its_number() {
        let this = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert_eq!(program(std::process::id()), Some(this));
        assert_eq!(program(0), None);
        assert_eq!(program(u32::MAX), None);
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
        assert_eq!(first_words(script("echo soloist 1.4.2; echo more"), long).as_deref(), Some("soloist 1.4.2"));
        assert_eq!(first_words(script("exit 3"), long), None);
        let began = std::time::Instant::now();
        assert_eq!(first_words(script("exec sleep 60"), Duration::from_millis(100)), None);
        assert!(began.elapsed() < Duration::from_secs(30));
    }
}
