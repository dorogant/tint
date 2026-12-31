//! Updates without GitHub and without the real app: versions, what the feed makes of its
//! answers, the daily look, and the way from an offer to the new copy. Putting that in
//! place is tested in `bundles`, on the Mac, and in `programs` for Windows.

#[cfg(target_os = "macos")]
mod bundles;
pub(super) mod programs;

use super::{Duration, Instant};
use crate::account::{self, Live};
use crate::computer::{Bare, Computer};
use crate::updates::feed::{self, Address, Feed, Files, LARGEST_ARCHIVE, LONGEST_ANSWER, LONGEST_SIGNATURE, Release, Reply, Transport, Version};
use crate::updates::{DAY, Install, Problem, RETRY, STEP, Source, Updates};
use crate::vault::{Vault, tests::Folder};
use base64::prelude::{BASE64_STANDARD, Engine};
use rune::{Env, Runtime, Shell};
use std::cell::RefCell;
use std::fs;
use std::io::{self, Cursor, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use tint_ui::app::{self, Backend, Farewell, Intent, State, Tint};
use tint_ui::updates::{Action, Activity, Offer};

const FEED: &str = "https://releases.test/latest";
const PAGE: &str = "https://releases.test/tag/v0.4.1";
/// The files for this system, and those for the other.
const ZIP: [&str; 2] = [feed::ARCHIVE, "https://releases.test/files/ours.zip"];
const SIGNATURE: [&str; 2] = [feed::SIGNATURE, "https://releases.test/files/ours.zip.sig"];
const OTHER_ZIP: [&str; 2] = [if cfg!(windows) { "Tint.zip" } else { "Tint-Windows.zip" }, "https://releases.test/files/other.zip"];
const OTHER_SIGNATURE: [&str; 2] =
    [if cfg!(windows) { "Tint.zip.sig" } else { "Tint-Windows.zip.sig" }, "https://releases.test/files/other.zip.sig"];

/// A time of day, in seconds since 1970.
const NOW: f64 = 1_800_000_000.0;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap_or_else(|| panic!("{text:?} is a version"))
}

fn https(address: &str) -> Address {
    Address::parse(address).unwrap_or_else(|| panic!("{address:?} is an https address"))
}

/// Where the release that is out is looked for: where every copy made for others looks, or, for one
/// that nobody is offered yet, the address given as `TINT_TEST_FEED`.
fn released() -> String {
    let script = include_str!("../../../../scripts/build-rune-app.sh");
    let address = script.lines().find_map(|line| line.strip_prefix("RELEASES="));
    std::env::var("TINT_TEST_FEED").unwrap_or_else(|_| address.expect("what copies made for others ask").to_owned())
}

// MARK: A stand-in for GitHub

type Answer = io::Result<Reply>;
type Answers = Box<dyn Fn(&str) -> Answer + Send>;

fn said(status: u16, body: impl Into<Vec<u8>>) -> Answer {
    let body = body.into();
    Ok(Reply { status, length: Some(body.len() as u64), tag: None, body: Box::new(Cursor::new(body)) })
}

/// What GitHub says of a release, trimmed to what matters.
fn release(tag: &str, files: &[[&str; 2]]) -> Answer {
    let file = |[name, address]: &[&str; 2]| format!(r#"{{"name":"{name}","size":6059807,"browser_download_url":"{address}"}}"#);
    let files = files.iter().map(file).collect::<Vec<_>>().join(",");
    let page = format!("https://releases.test/tag/{tag}");
    said(200, format!(r#"{{"html_url":"{page}","tag_name":"{tag}","name":"Tint","draft":false,"assets":[{files}]}}"#))
}

/// It answers as a test has it, and remembers what it was asked.
struct GitHub {
    asked: Mutex<Vec<[String; 2]>>,
    answers: Mutex<Answers>,
}

impl GitHub {
    fn new(answers: impl Fn(&str) -> Answer + Send + 'static) -> Arc<GitHub> {
        Arc::new(GitHub { asked: Mutex::default(), answers: Mutex::new(Box::new(answers)) })
    }

    /// With 0.4.1 out: what is said of it, and its two files.
    fn with_a_release(zip: Vec<u8>, signature: String) -> Arc<GitHub> {
        GitHub::new(move |address| match address {
            FEED => release("v0.4.1", &[ZIP, SIGNATURE]),
            _ if address == ZIP[1] => said(200, zip.clone()),
            _ if address == SIGNATURE[1] => said(200, signature.clone() + "\n"),
            _ => said(404, ""),
        })
    }

    fn answers(&self, answers: impl Fn(&str) -> Answer + Send + 'static) {
        *self.answers.lock().unwrap() = Box::new(answers);
    }

    /// The addresses asked for since the last time this was.
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().drain(..).map(|[address, _]| address).collect()
    }
}

impl Transport for Arc<GitHub> {
    fn open(&self, address: &str, accept: &str) -> Answer {
        self.asked.lock().unwrap().push([address.into(), accept.into()]);
        self.answers.lock().unwrap()(address)
    }
}

// MARK: Versions and the feed

#[test]
fn versions_are_compared_number_by_number() {
    for (newer, older) in [("0.4.1", "0.4.0"), ("0.4.10", "0.4.9"), ("0.10", "0.9.9"), ("1", "0.99.99"), ("0.4.0.1", "0.4")] {
        assert!(v(newer) > v(older), "{newer} is newer than {older}");
    }
    // A tag's v, trailing zeros and spaces make no difference.
    for (one, other) in [("v0.4.1", "0.4.1"), ("0.4", "0.4.0"), ("v0.4.0.0", "0.4"), (" 1.0.0\n", "1"), ("0", "0.0.0")] {
        assert_eq!(v(one), v(other));
    }
    for (text, shown) in [("0.4", "0.4.0"), ("v1.2.3.4", "1.2.3.4"), ("2", "2.0.0"), ("0.10.0", "0.10.0")] {
        assert_eq!(v(text).to_string(), shown);
    }
    let none = ["", "v", "0.5.0-beta", "1..2", "a.b", "1.2.3.4.5", "-1", "+1", "1.x", "nightly", "１.0", "1.0 beta", "1234567.0"];
    for text in none {
        assert_eq!(Version::parse(text), None, "{text:?}");
    }
    assert!(Version::parse(account::VERSION).is_some(), "a build's own version is none that can be compared");
}

#[test]
fn the_latest_release_is_read_with_its_page_and_its_files() {
    let github = GitHub::new(|_| release("v0.4.1", &[OTHER_ZIP, OTHER_SIGNATURE, ["notes.txt", "https://releases.test/notes"], ZIP, SIGNATURE]));
    let feed = Feed::new(FEED, github.clone());
    let files = Files { archive: https(ZIP[1]), signature: https(SIGNATURE[1]) };
    let known = Release { version: v("0.4.1"), page: https(PAGE), files: Some(files) };
    assert_eq!(feed.latest(), Ok(Some(known.clone())));
    assert_eq!(*github.asked.lock().unwrap(), [[FEED, "application/vnd.github+json"]]);
    // It is kept between runs as it was read.
    let kept = serde_json::to_string(&known).unwrap();
    assert_eq!(serde_json::from_str::<Release>(&kept).unwrap(), known);
    assert!(serde_json::from_str::<Release>(&kept.replace("https", "http")).is_err());

    // Without both files, with the other system's alone, or with one where anybody could have
    // changed it, there is only its page.
    let plain = [SIGNATURE[0], "http://releases.test/files/ours.zip.sig"];
    let local = [ZIP[0], "file:///tmp/ours.zip"];
    let without = [&[][..], &[ZIP], &[SIGNATURE], &[ZIP, OTHER_SIGNATURE], &[OTHER_ZIP, OTHER_SIGNATURE], &[ZIP, plain], &[local, SIGNATURE]];
    for files in without {
        let files: Vec<[&'static str; 2]> = files.to_vec();
        github.answers(move |_| release("v0.4.1", &files));
        assert_eq!(feed.latest(), Ok(Some(Release { files: None, ..known.clone() })));
    }
    let none = format!(r#"{{"html_url":"{PAGE}","tag_name":"v0.4.1","assets":null}}"#);
    github.answers(move |_| said(200, none.clone()));
    assert_eq!(feed.latest(), Ok(Some(Release { files: None, ..known })));
}

#[test]
fn an_answer_that_is_no_release_says_what_is_wrong() {
    let github = GitHub::new(|_| release("nightly", &[ZIP, SIGNATURE]));
    let feed = Feed::new(FEED, github.clone());
    assert_eq!(feed.latest(), Ok(None), "a tag that isn't a version is passed over");
    let bodies = [
        "<html>".to_owned(),
        "{}".to_owned(),
        r#"{"html_url":"javascript:alert(1)","tag_name":"v0.4.1"}"#.to_owned(),
        " ".repeat(LONGEST_ANSWER as usize + 1),
    ];
    for body in bodies {
        github.answers(move |_| said(200, body.clone()));
        assert_eq!(feed.latest(), Err(Problem::Unexpected));
    }
    let statuses = [
        // A repository with no releases yet.
        (404, Ok(None)),
        (403, Err(Problem::Busy)),
        (429, Err(Problem::Busy)),
        (500, Err(Problem::Unreachable)),
        (503, Err(Problem::Unreachable)),
        (418, Err(Problem::Unexpected)),
    ];
    for (status, expected) in statuses {
        github.answers(move |_| said(status, ""));
        assert_eq!(feed.latest(), expected, "{status}");
    }
    github.answers(|_| Err(ErrorKind::NotConnected.into()));
    assert_eq!(feed.latest(), Err(Problem::Unreachable));
}

/// A connection that ends in the middle, or a disk that is full.
struct BreaksOff(ErrorKind);

impl Read for BreaksOff {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(self.0.into())
    }
}

fn half(kind: ErrorKind) -> Answer {
    Ok(Reply { status: 200, length: Some(8), tag: None, body: Box::new(Cursor::new("half").chain(BreaksOff(kind))) })
}

#[test]
fn a_release_s_files_are_only_taken_whole() {
    let signature = BASE64_STANDARD.encode([7; 64]);
    let written = signature.clone() + "\n";
    let github = GitHub::new(move |_| said(200, written.clone()));
    let feed = Feed::new(FEED, github.clone());
    assert_eq!(feed.signature(&https(SIGNATURE[1])), Ok(signature));
    let bodies = [
        (b"not base64 at all!".to_vec(), Problem::BadSignature),
        (BASE64_STANDARD.encode([7; 63]).into_bytes(), Problem::BadSignature),
        (vec![0xff; 88], Problem::BadSignature),
        (vec![b'A'; LONGEST_SIGNATURE as usize + 4], Problem::Unexpected),
    ];
    for (body, problem) in bodies {
        github.answers(move |_| said(200, body.clone()));
        assert_eq!(feed.signature(&https(SIGNATURE[1])), Err(problem));
    }

    let folder = Folder::new("files");
    let file = folder.0.join("Tint.zip");
    let take = |answer: fn() -> Answer| {
        github.answers(move |_| answer());
        let _ = fs::remove_file(&file);
        feed.download(&https(ZIP[1]), &file, &mut |_, _| true)
    };
    assert_eq!(take(|| said(200, "")), Err(Problem::Damaged));
    assert_eq!(take(|| said(404, "gone")), Err(Problem::Unexpected));
    assert_eq!(take(|| said(502, "")), Err(Problem::Unreachable));
    assert_eq!(take(|| half(ErrorKind::ConnectionReset)), Err(Problem::Stopped));
    assert_eq!(take(|| half(ErrorKind::TimedOut)), Err(Problem::Stopped));
    assert_eq!(take(|| half(ErrorKind::StorageFull)), Err(Problem::NoRoom));
    assert_eq!(take(|| said(200, "zip")), Ok(()));
    assert_eq!(fs::read(&file).unwrap(), b"zip");
    let again = feed.download(&https(ZIP[1]), &file, &mut |_, _| true);
    assert_eq!(again, Err(Problem::NotWritable), "it wrote over a file that was there");
    // One that is no Tint is turned away for what it says it is, before any of it is fetched.
    let huge = || Ok(Reply { status: 200, length: Some(LARGEST_ARCHIVE + 1), tag: None, body: Box::new(BreaksOff(ErrorKind::Other)) });
    assert_eq!(take(huge), Err(Problem::Damaged));
}

/// A full disk takes no empty folder either, and moving Tint to another one would help nobody.
#[test]
fn a_disk_that_takes_no_folder_for_the_download_is_called_full() {
    for full in [ErrorKind::StorageFull, ErrorKind::QuotaExceeded] {
        assert_eq!(Problem::writing(full.into()), Problem::NoRoom);
    }
    for other in [ErrorKind::PermissionDenied, ErrorKind::ReadOnlyFilesystem] {
        assert_eq!(Problem::writing(other.into()), Problem::NotWritable);
    }
}

// MARK: One run of Tint

/// What would put a new copy in place. It only writes down what it was given.
#[derive(Default)]
struct Hands {
    /// Before the download, and after it.
    refuses: [Mutex<Option<Problem>>; 2],
    /// It waits for a word, or for the end of whoever would send it.
    held: Mutex<Option<Receiver<()>>>,
    did: Mutex<Vec<String>>,
}

impl Hands {
    fn answer(&self, step: usize) -> Result<(), Problem> {
        self.refuses[step].lock().unwrap().map_or(Ok(()), Err)
    }

    fn did(&self) -> Vec<String> {
        std::mem::take(&mut self.did.lock().unwrap())
    }
}

impl Install for Arc<Hands> {
    fn preflight(&self) -> Result<(), Problem> {
        self.answer(0)
    }

    fn install(&self, archive: &Path, signature: &str) -> Result<Farewell, Problem> {
        self.answer(1)?;
        if let Some(held) = self.held.lock().unwrap().take() {
            let _ = held.recv();
        }
        let zip = fs::read_to_string(archive).expect("the archive");
        self.did.lock().unwrap().extend([format!("install {zip} {signature}"), archive.display().to_string()]);
        let hands = self.clone();
        Ok(Box::new(move || hands.did.lock().unwrap().push("clear".into())))
    }
}

/// A computer with a copy of Tint on it, and that stand-in behind its network.
struct Here {
    running: &'static str,
    github: Arc<GitHub>,
    /// None on one where a copy can't be replaced.
    install: Option<fn() -> Box<dyn Install>>,
    browsed: Mutex<Vec<String>>,
}

thread_local! {
    static HANDS: Arc<Hands> = Arc::default();
}

fn hands() -> Arc<Hands> {
    HANDS.with(Arc::clone)
}

impl Here {
    fn new(running: &'static str, github: &Arc<GitHub>) -> Arc<Here> {
        Arc::new(Here { running, github: github.clone(), install: Some(|| Box::new(hands())), browsed: Mutex::default() })
    }
}

impl Computer for Here {
    fn browse(&self, address: &str) -> bool {
        self.browsed.lock().unwrap().push(address.into());
        true
    }

    fn updates(&self) -> Option<Source> {
        let feed = Feed::new(FEED, self.github.clone());
        Some(Source { version: v(self.running), feed, installer: self.install.map(|install| install()) })
    }
}

fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// What a window knows of updates, polled as its frames would.
struct Run {
    updates: Updates,
    state: State,
    now: f64,
}

impl Run {
    fn start(computer: Arc<dyn Computer>, vault: &Vault, now: f64) -> Run {
        let mut run = Run { updates: Updates::new(vault.clone(), computer), state: State::default(), now };
        run.updates.start(&mut run.state, Arc::new(|| {}));
        run
    }

    fn send(&mut self, action: Action) {
        self.updates.send(&mut self.state, action, self.now);
    }

    /// Until nothing goes on, or the window would be gone. What went on meanwhile.
    fn settle(&mut self) -> Vec<Activity> {
        let mut seen = Vec::new();
        wait("an end to it", || {
            self.updates.poll(&mut self.state, self.now);
            let activity = self.state.updates.activity;
            if seen.last() != Some(&activity) {
                seen.push(activity);
            }
            matches!(activity, Activity::Idle | Activity::Reopening)
        });
        seen
    }

    fn checked(&self) -> Option<f64> {
        self.state.updates.checked.as_ref().map(|(at, _)| *at)
    }

    fn offer(&self) -> Option<&Offer> {
        self.state.updates.offer.as_ref()
    }

    fn problem(&self) -> &str {
        self.state.updates.problem.as_deref().unwrap_or_default()
    }
}

fn offer(version: &str, installs: bool) -> Offer {
    Offer { version: version.into(), installs }
}

#[test]
fn a_build_that_wasnt_told_where_its_releases_are_says_nothing_of_them() {
    assert!(Source::built_in().is_none(), "a build is told by the script that makes a release, and never here");
    let mut run = Run::start(Arc::new(Bare), &Vault::default(), NOW);
    for action in [Action::Check, Action::Install, Action::Page, Action::Automatic(true)] {
        run.send(action);
        assert_eq!(run.settle(), [Activity::Idle]);
    }
    assert!(!run.state.updates.on && run.checked().is_none() && run.offer().is_none());
}

#[test]
fn it_looks_once_a_day_and_keeps_what_it_was_told() {
    let folder = Folder::new("daily");
    let vault = Vault::at(folder.0.clone());
    let github = GitHub::new(|_| release("v0.4.0", &[ZIP, SIGNATURE]));
    let here = Here::new("0.4.0", &github);
    let mut run = Run::start(here.clone(), &vault, NOW);
    let first = &run.state.updates;
    assert!(first.on && first.installs && first.automatic && first.offer.is_none() && first.checked.is_none());
    run.settle();
    assert_eq!(github.asked(), [FEED]);
    assert_eq!((run.checked(), run.offer(), run.problem()), (Some(NOW), None, ""));
    run.now += DAY - 60.0;
    run.settle();
    assert!(github.asked().is_empty(), "it asked twice in a day");
    vault.flush();
    assert_eq!(Run::start(here.clone(), &vault, run.now).checked(), Some(NOW));

    // The next day a newer one is out. Nobody is asked while nobody looks.
    github.answers(|_| release("v0.4.1", &[ZIP, SIGNATURE]));
    run.now += 120.0;
    run.state.visible = false;
    run.settle();
    assert!(github.asked().is_empty());
    run.state.visible = true;
    run.settle();
    assert_eq!(github.asked(), [FEED]);
    assert_eq!(run.offer(), Some(&offer("0.4.1", true)));

    // It is offered at the next start without a question, until it is what runs.
    vault.flush();
    let mut next = Run::start(here, &vault, run.now + 60.0);
    next.settle();
    assert_eq!(next.offer(), Some(&offer("0.4.1", true)));
    assert_eq!(Run::start(Here::new("0.4.1", &github), &vault, run.now).offer(), None);
    assert!(github.asked().is_empty());
}

#[test]
fn a_look_that_fails_says_why_and_is_tried_again_in_an_hour() {
    let github = GitHub::new(|_| Err(ErrorKind::TimedOut.into()));
    let mut run = Run::start(Here::new("0.4.0", &github), &Vault::default(), NOW);
    run.settle();
    assert_eq!((github.asked().len(), run.checked()), (1, None), "a look that wasn't answered isn't one");
    assert_eq!(run.problem(), "GitHub can't be reached. Check the connection and try again.");
    run.now += RETRY - 60.0;
    run.settle();
    assert!(github.asked().is_empty());
    github.answers(|_| release("v0.4.1", &[ZIP, SIGNATURE]));
    run.now += 120.0;
    run.settle();
    assert_eq!((github.asked().len(), run.problem()), (1, ""));
    assert_eq!(run.offer(), Some(&offer("0.4.1", true)));
    // The clock was years ahead, and has been put right.
    run.now -= 4000.0 * DAY;
    run.settle();
    assert_eq!((github.asked().len(), run.checked()), (1, Some(run.now)));
    // A look whose thread ends without a word is over too, and takes no offer away.
    github.answers(|_| std::panic::resume_unwind(Box::new(())));
    run.send(Action::Check);
    run.settle();
    assert_eq!(run.problem(), "GitHub's answer couldn't be read. Try again later.");
    assert_eq!(run.offer(), Some(&offer("0.4.1", true)));
}

#[test]
fn with_its_own_looks_turned_off_it_asks_only_when_it_is_told_to() {
    let folder = Folder::new("quiet");
    let vault = Vault::at(folder.0.clone());
    let github = GitHub::new(|_| release("v0.4.1", &[ZIP, SIGNATURE]));
    let here = Here::new("0.4.0", &github);
    let mut run = Run::start(here.clone(), &vault, NOW);
    run.send(Action::Automatic(false));
    run.now += 10.0 * DAY;
    run.settle();
    assert!(github.asked().is_empty() && !run.state.updates.automatic);
    vault.flush();
    assert!(!Run::start(here, &vault, NOW).state.updates.automatic, "the choice wasn't kept");
    run.send(Action::Check);
    assert_eq!(run.state.updates.activity, Activity::Checking);
    // A second press while it looks asks nothing more.
    run.send(Action::Check);
    run.settle();
    assert_eq!((github.asked().len(), run.offer()), (1, Some(&offer("0.4.1", true))));
    // Turned on again it waits for its day.
    run.send(Action::Automatic(true));
    run.settle();
    assert!(github.asked().is_empty());
    run.now += DAY;
    run.settle();
    assert_eq!(github.asked().len(), 1);
    // Written before the folder goes, not after.
    vault.flush();
}

#[test]
fn what_cant_be_installed_from_here_is_offered_by_its_page() {
    let unsigned = GitHub::new(|_| release("v0.4.1", &[ZIP]));
    let signed = GitHub::with_a_release(b"zip".to_vec(), BASE64_STANDARD.encode([7; 64]));
    let fixed = Here { running: "0.4.0", github: signed, install: None, browsed: Mutex::default() };
    for (here, installs) in [(Here::new("0.4.0", &unsigned), true), (Arc::new(fixed), false)] {
        let mut run = Run::start(here.clone(), &Vault::default(), NOW);
        run.settle();
        assert_eq!((run.state.updates.installs, run.offer()), (installs, Some(&offer("0.4.1", false))));
        here.github.asked();
        run.send(Action::Install);
        assert_eq!(run.settle(), [Activity::Idle]);
        assert!(here.github.asked().is_empty() && hands().did().is_empty());
        run.send(Action::Page);
        wait("its page", || *here.browsed.lock().unwrap() == [PAGE]);
    }
}

#[test]
fn an_offer_is_taken_from_the_download_to_the_new_copy() {
    let _alone = alone();
    let signature = BASE64_STANDARD.encode([7; 64]);
    let github = GitHub::with_a_release(b"zip".to_vec(), signature.clone());
    let mut run = Run::start(Here::new("0.4.0", &github), &Vault::default(), NOW);
    run.settle();
    assert_eq!(github.asked(), [FEED]);

    // Every way it can go wrong is said, and leaves the offer to be tried again.
    let system = if cfg!(windows) { "Windows stopped Tint" } else { "macOS stopped Tint" };
    let refusals = [(0, Problem::Refused, system), (1, Problem::BadSignature, "The download doesn't carry")];
    for (step, problem, words) in refusals {
        *hands().refuses[step].lock().unwrap() = Some(problem);
        run.send(Action::Install);
        assert_eq!(run.settle().last(), Some(&Activity::Idle));
        assert!(run.problem().starts_with(words), "{}", run.problem());
        assert_eq!(run.offer(), Some(&offer("0.4.1", true)));
        // What can't be put in place isn't fetched.
        assert_eq!(github.asked(), if step == 0 { vec![] } else { vec![SIGNATURE[1], ZIP[1]] });
        *hands().refuses[step].lock().unwrap() = None;
    }
    assert!(hands().did().is_empty());

    run.send(Action::Install);
    assert_eq!((run.state.updates.activity, run.problem()), (Activity::Downloading, ""));
    assert_eq!(run.settle().last(), Some(&Activity::Reopening));
    assert_eq!(github.asked(), [SIGNATURE[1], ZIP[1]]);
    let did = hands().did();
    assert_eq!(did[0], format!("install zip {signature}"));
    assert!(!Path::new(&did[1]).parent().unwrap().exists(), "the download was left behind");
    // From here on it only ends.
    run.now += 10.0 * DAY;
    for action in [Action::Install, Action::Check] {
        run.send(action);
        assert_eq!(run.settle(), [Activity::Reopening]);
    }
    assert!(github.asked().is_empty() && hands().did().is_empty());
    assert!(run.updates.quit(&run.state).is_none() && run.updates.quit(&run.state).is_none());
    assert_eq!(hands().did(), ["clear"]);
}

// MARK: A download on its way

/// The archive as its connection brings it: a piece whenever the test sends one, and its
/// end when the test hangs up.
struct Trickle {
    pieces: Receiver<Vec<u8>>,
    left: Cursor<Vec<u8>>,
}

impl Read for Trickle {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.left.position() == self.left.get_ref().len() as u64 {
            let Ok(piece) = self.pieces.recv() else { return Ok(0) };
            self.left = Cursor::new(piece);
        }
        self.left.read(into)
    }
}

/// GitHub with 0.4.1 out, whose archive comes from the hand that is given back. It has one
/// for each time the archive is asked for.
fn trickling(length: Option<u64>, times: usize) -> (Arc<GitHub>, Vec<Sender<Vec<u8>>>) {
    let (hands, bodies): (Vec<_>, Vec<_>) = (0..times).map(|_| mpsc::channel()).unzip();
    let bodies = Mutex::new(bodies.into_iter());
    let signature = BASE64_STANDARD.encode([7; 64]);
    let github = GitHub::new(move |address| match address {
        FEED => release("v0.4.1", &[ZIP, SIGNATURE]),
        _ if address == ZIP[1] => {
            let pieces = bodies.lock().unwrap().next().expect("the archive was asked for once too often");
            Ok(Reply { status: 200, length, tag: None, body: Box::new(Trickle { pieces, left: Cursor::default() }) })
        }
        _ => said(200, signature.clone()),
    });
    (github, hands)
}

/// Brings so many bytes, the last of them once a word about them is due again.
fn bring(pieces: &Sender<Vec<u8>>, bytes: usize) {
    pieces.send(vec![b'a'; bytes - 1]).unwrap();
    std::thread::sleep(STEP * 2);
    pieces.send(vec![b'a']).unwrap();
}

/// The downloads this program has folders for.
fn folders() -> usize {
    let own = format!("tint-update-{}-", std::process::id());
    let there = fs::read_dir(std::env::temp_dir()).expect("the temporary folder").flatten();
    there.filter(|entry| entry.file_name().to_string_lossy().starts_with(&own)).count()
}

/// For a test that downloads: one at a time, or the ones that count folders find another's.
fn alone() -> MutexGuard<'static, ()> {
    static DOWNLOADS: Mutex<()> = Mutex::new(());
    DOWNLOADS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Run {
    /// Polls until it has said that so much is here. No poll may ask for a view meanwhile.
    fn hears(&mut self, part: f32, words: &str) {
        wait(words, || {
            assert!(!self.updates.poll(&mut self.state, self.now), "a view was asked for on the way to {words:?}");
            self.state.updates.progress.told() == (part, words.into())
        });
    }
}

#[test]
fn a_download_says_how_far_it_is_and_ends_where_it_is_called_off() {
    let _alone = alone();
    let (github, mut pieces) = trickling(Some(4_000_000), 2);
    let (second, first) = (pieces.pop().unwrap(), pieces.pop().unwrap());
    let mut run = Run::start(Here::new("0.4.0", &github), &Vault::default(), NOW);
    run.settle();
    // Nothing is on its way, so there is nothing to call off.
    run.send(Action::Cancel);
    assert_eq!((run.settle(), run.offer()), (vec![Activity::Idle], Some(&offer("0.4.1", true))));

    run.send(Action::Install);
    assert_eq!(run.state.updates.progress.told(), (0.0, String::new()));
    run.hears(0.0, "0.0 of 4.0 MB");
    bring(&first, 1_000_000);
    run.hears(0.25, "1.0 of 4.0 MB");
    bring(&first, 2_000_000);
    run.hears(0.75, "3.0 of 4.0 MB");
    assert_eq!((run.state.updates.activity, folders()), (Activity::Downloading, 1));

    // It is over at once for the listener, with nothing to complain of and the offer still there.
    run.send(Action::Cancel);
    assert_eq!((run.state.updates.activity, run.problem()), (Activity::Idle, ""));
    assert_eq!(run.offer(), Some(&offer("0.4.1", true)));
    // Its thread hears of it with the next piece, and leaves nothing behind.
    wait("the end of the thread", || first.send(vec![b'a'; 10_000]).is_err());
    wait("the folder to go", || folders() == 0);
    assert_eq!(run.settle(), [Activity::Idle]);
    assert!(hands().did().is_empty() && run.problem().is_empty());

    // Another try begins at the start, and this one goes all the way.
    run.send(Action::Install);
    assert_eq!(run.state.updates.progress.told(), (0.0, String::new()));
    second.send(b"zip".to_vec()).unwrap();
    drop(second);
    assert_eq!(run.settle().last(), Some(&Activity::Reopening));
    assert!(hands().did()[0].starts_with("install zip"));
    assert_eq!(folders(), 0);
}

/// The press and the end of the download can fall on the same moment. What the window shows
/// decides: nothing is put in place that the listener has called off.
#[test]
fn what_was_called_off_as_it_arrived_is_not_put_in_place() {
    let _alone = alone();
    let (github, mut pieces) = trickling(None, 1);
    let first = pieces.pop().unwrap();
    let mut run = Run::start(Here::new("0.4.0", &github), &Vault::default(), NOW);
    run.settle();
    run.send(Action::Install);
    bring(&first, 1_300_000);
    // How much there will be isn't said, so only how much is here is.
    run.hears(0.0, "1.3 MB");
    drop(first);
    // All of it is here, and the window hasn't looked yet.
    std::thread::sleep(Duration::from_millis(60));
    assert!(hands().did().is_empty(), "it is put in place behind the window's back");
    run.send(Action::Cancel);
    wait("the folder to go", || folders() == 0);
    assert_eq!(run.settle(), [Activity::Idle]);
    assert!(hands().did().is_empty());
}

#[test]
fn a_download_that_breaks_off_says_so_and_can_be_tried_again() {
    let _alone = alone();
    let github = GitHub::with_a_release(b"zip".to_vec(), BASE64_STANDARD.encode([7; 64]));
    let mut run = Run::start(Here::new("0.4.0", &github), &Vault::default(), NOW);
    run.settle();
    github.answers(|address| if address == ZIP[1] { half(ErrorKind::ConnectionReset) } else { said(200, BASE64_STANDARD.encode([7; 64])) });
    run.send(Action::Install);
    assert_eq!(run.settle().last(), Some(&Activity::Idle));
    assert_eq!(run.problem(), "The download stopped before all of it was here. Check the connection and try again.");
    assert_eq!(run.offer(), Some(&offer("0.4.1", true)));
    github.answers(|address| if address == ZIP[1] { said(200, "zip") } else { said(200, BASE64_STANDARD.encode([7; 64])) });
    run.send(Action::Install);
    assert_eq!((run.settle().last(), run.problem()), (Some(&Activity::Reopening), ""));
}

// MARK: The window

thread_local! {
    /// The computer of the test on this thread: a window is opened by a plain function.
    static HERE: RefCell<Arc<dyn Computer>> = RefCell::new(Arc::new(Bare));
}

fn open() -> Runtime<Tint> {
    fn tint() -> Tint {
        account::window(Vault::default(), HERE.with_borrow(Arc::clone))
    }
    let mut runtime = app::window("Updates", tint, &[]).headless_runtime(app::SIZE, Env { system_dark: true, scale: 1.0 });
    runtime.frame(0.0);
    runtime
}

fn until(runtime: &mut Runtime<Tint>, what: &str, done: impl Fn(&Runtime<Tint>) -> bool) {
    wait(what, || {
        runtime.frame(0.016);
        done(runtime)
    });
}

fn tap(runtime: &mut Runtime<Tint>, key: &str) {
    let ([left, top, width, height], _) = runtime.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    runtime.pointer_down(left + width / 2.0, top + height / 2.0);
    runtime.pointer_up(left + width / 2.0, top + height / 2.0);
    // Long enough for what it opens to come to rest.
    for _ in 0..90 {
        runtime.frame(0.016);
    }
}

#[test]
fn the_window_goes_from_the_line_in_the_sidebar_to_the_new_copy() {
    let _alone = alone();
    let mut runtime = open();
    runtime.frame(1.0);
    assert!(!runtime.state.updates.on && runtime.find("update").is_none());

    HERE.set(Here::new("0.4.0", &GitHub::with_a_release(b"zip".to_vec(), BASE64_STANDARD.encode([7; 64]))));
    let mut runtime = open();
    until(&mut runtime, "the offer", |runtime| runtime.presented("update").is_some());
    for _ in 0..90 {
        runtime.frame(0.016);
    }
    tap(&mut runtime, "update");
    assert_eq!(runtime.shell_request, None);
    tap(&mut runtime, "updates-install");
    until(&mut runtime, "Tint reopening", |runtime| runtime.shell_request == Some(Shell::Relaunch));
    assert!(hands().did()[0].starts_with("install zip"));
    runtime.state.backend::<Live>().expect("this computer's backend").quit(&mut State::default());
    assert_eq!(hands().did(), ["clear"], "the old copy is cleared away as Tint ends");
}

/// On Windows no file has Tint's name for a part of that.
#[test]
fn a_tint_closed_while_the_new_copy_is_put_in_place_ends_after_that() {
    let _alone = alone();
    HERE.set(Here::new("0.4.0", &GitHub::with_a_release(b"zip".to_vec(), BASE64_STANDARD.encode([7; 64]))));
    let mut runtime = open();
    until(&mut runtime, "the offer", |runtime| runtime.state.updates.offer.is_some());
    let (go_on, held) = mpsc::channel();
    *hands().held.lock().unwrap() = Some(held);
    let mut state: State = std::mem::take(&mut runtime.state);
    let live = runtime.state.backend::<Live>().expect("this computer's backend");
    live.send(&mut state, Intent::Updates(Action::Install));
    wait("the download", || {
        live.poll(&mut state);
        state.updates.activity == Activity::Installing
    });
    let farewell = live.quit(&mut state).expect("something to wait for");
    let (over, ended) = mpsc::channel();
    std::thread::spawn(move || {
        farewell();
        let _ = over.send(());
    });
    assert!(ended.recv_timeout(Duration::from_millis(200)).is_err(), "it ended in the middle of it");
    go_on.send(()).unwrap();
    ended.recv_timeout(Duration::from_secs(10)).expect("an end to it");
    let did = hands().did();
    assert!(did[0].starts_with("install zip") && did.last().unwrap() == "clear", "{did:?}");
}
