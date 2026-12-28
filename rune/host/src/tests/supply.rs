//! Tint's Soloist without Spotify: a made-up server has the builds, and a made-up program is a file that says which
//! one it is. None of these is ever started.

use super::updates::programs;
use super::{Gate, waker};
use crate::engine::supply::{Source, Supply};
use crate::updates::feed::{Reply, Transport};
use crate::updates::{DAY, Problem, RETRY};
use crate::vault::tests::Folder;
use std::fs;
use std::io::{self, Cursor, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tint_ui::app::State;
use tint_ui::model::Stage;

/// A time of day, in seconds since 1970.
const NOW: f64 = 1_800_000_000.0;
const PROGRAM: &str = if cfg!(windows) { "soloist.exe" } else { "soloist" };

/// What the server has: the tag it gives it, and what it sends.
type Build = Arc<dyn Fn() -> io::Result<Reply> + Send + Sync>;

struct Server {
    has: Mutex<Build>,
    asked: AtomicUsize,
}

impl Transport for Arc<Server> {
    fn open(&self, address: &str, _: &str) -> io::Result<Reply> {
        assert!(address.starts_with("https://soloist-builds.spotifycdn.com/"), "{address}");
        self.asked.fetch_add(1, Ordering::SeqCst);
        let has = self.has.lock().unwrap().clone();
        has()
    }
}

/// An archive as Spotify makes it for this system, with this text for a program.
fn archive(name: &str, program: &str) -> Vec<u8> {
    if cfg!(windows) {
        return programs::zip(&[("CHANGELOG.md", b"made up"), (name, program.as_bytes())]);
    }
    let folder = Folder::new("archive");
    fs::write(folder.0.join("CHANGELOG.md"), "made up").unwrap();
    fs::write(folder.0.join(name), program).unwrap();
    let packed = std::process::Command::new("/usr/bin/tar").arg("-czf").arg("-").arg("-C").arg(&folder.0).args(["CHANGELOG.md", name]).output();
    packed.expect("a program every Mac has").stdout
}

fn sends(status: u16, tag: Option<&str>, body: Vec<u8>) -> Build {
    let tag = tag.map(str::to_owned);
    Arc::new(move || Ok(Reply { status, length: Some(body.len() as u64), tag: tag.clone(), body: Box::new(Cursor::new(body.clone())) }))
}

/// The build of this number, which is its tag as well.
fn build(number: &str) -> Build {
    sends(200, Some(number), archive(PROGRAM, &format!("soloist {number}")))
}

fn at(server: &Arc<Server>) -> Source {
    let says = |program: &Path| fs::read_to_string(program).ok()?.strip_prefix("soloist ").map(str::to_owned);
    let trusts = |program: &Path| fs::read_to_string(program).is_ok_and(|said| !said.contains("somebody else's"));
    Source { transport: Box::new(server.clone()), trusts, says }
}

/// Where the build of this number is to be had.
pub(crate) fn source(number: &str) -> Source {
    at(&Arc::new(Server { has: Mutex::new(build(number)), asked: AtomicUsize::new(0) }))
}

struct Bench {
    folder: Folder,
    server: Arc<Server>,
    supply: Arc<Supply>,
}

impl Bench {
    fn new(has: Build) -> Bench {
        let folder = Folder::new("supply");
        let server = Arc::new(Server { has: Mutex::new(has), asked: AtomicUsize::new(0) });
        Bench { supply: Bench::supply(&folder, &server), folder, server }
    }

    /// As at a start of Tint.
    fn supply(folder: &Folder, server: &Arc<Server>) -> Arc<Supply> {
        Arc::new(Supply::new(&folder.vault(), Some(at(server))))
    }

    fn has(&self, build: Build) {
        *self.server.has.lock().unwrap() = build;
    }

    fn ready(&self, expired: bool) -> Result<String, Problem> {
        let program = self.supply.ready(expired, NOW, &waker().0)?;
        assert_eq!(program, self.bin().join(PROGRAM), "Windows' firewall would ask again");
        Ok(fs::read_to_string(program).unwrap())
    }

    fn bin(&self) -> PathBuf {
        self.folder.0.join("Rune/Caches/Soloist")
    }

    /// Every file and folder there by name, but for what is known of them.
    fn there(&self) -> Vec<String> {
        let names = fs::read_dir(self.bin()).into_iter().flatten().map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut there: Vec<_> = names.filter(|name| name != "soloist.json").collect();
        there.sort();
        there
    }

    /// How often the server was asked since the last time this was.
    fn asked(&self) -> usize {
        self.server.asked.swap(0, Ordering::SeqCst)
    }

    /// A frame of the window at this time of day, and what comes of it.
    fn frame(&self, state: &mut State, now: f64) {
        self.supply.follow(state, now, &waker().0);
        let deadline = Instant::now() + Duration::from_millis(60);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
            self.supply.follow(state, now, &waker().0);
        }
    }
}

fn playing() -> State {
    let mut state = State::default();
    state.engine.stage = Stage::Ready;
    state
}

#[test]
fn the_player_is_downloaded_for_its_first_start_and_not_again() {
    let bench = Bench::new(build("1.0"));
    assert_eq!(bench.ready(false).as_deref(), Ok("soloist 1.0"));
    assert_eq!(bench.there(), [PROGRAM], "something of the download is left");
    assert_eq!(bench.asked(), 1);
    // What travels to another computer of theirs doesn't say there which one is here.
    assert_eq!(fs::read_dir(bench.folder.0.join("Rune")).unwrap().count(), 1, "something is kept outside of the caches");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_ne!(fs::metadata(bench.bin()).unwrap().permissions().mode() & 0o100, 0);
    }
    // Offline from here on, this Tint and the next one.
    bench.has(Arc::new(|| Err(ErrorKind::HostUnreachable.into())));
    assert_eq!(bench.ready(false).as_deref(), Ok("soloist 1.0"));
    let next = Bench::supply(&bench.folder, &bench.server).ready(false, NOW, &waker().0);
    assert!(next.is_ok_and(|program| program.is_file()));
    assert_eq!(bench.asked(), 0);
}

#[test]
fn a_newer_player_waits_until_the_one_that_runs_has_ended() {
    let bench = Bench::new(build("1.0"));
    bench.ready(false).unwrap();
    bench.asked();
    let mut state = playing();
    bench.frame(&mut state, NOW + 1.0);
    assert_eq!((state.engine.found.as_deref(), bench.asked()), (Some("1.0"), 0));
    bench.has(build("2.0"));
    bench.frame(&mut state, NOW + DAY + 1.0);
    assert_eq!((state.engine.found.as_deref(), state.engine.fetching, bench.asked()), (Some("2.0"), false, 1));
    let runs = fs::read_to_string(bench.bin().join(PROGRAM)).unwrap();
    assert_eq!((runs.as_str(), bench.there().len()), ("soloist 1.0", 2), "it was taken from under the one that runs");
    // Tint is closed and opened again, with the network gone.
    bench.supply.follow(&mut state, NOW + DAY + 2.0, &waker().0);
    bench.has(Arc::new(|| Err(ErrorKind::HostUnreachable.into())));
    assert_eq!(bench.ready(false).as_deref(), Ok("soloist 2.0"));
    assert_eq!((bench.there(), bench.asked()), (vec![PROGRAM.to_owned()], 0));
}

/// Eleven megabytes, for a build that is there already.
#[test]
fn the_same_build_is_not_downloaded_twice() {
    struct Unread;
    impl Read for Unread {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("it is read all the same");
        }
    }
    let bench = Bench::new(build("1.0"));
    bench.ready(false).unwrap();
    bench.asked();
    bench.has(Arc::new(|| Ok(Reply { status: 200, length: Some(11_156_004), tag: Some("1.0".into()), body: Box::new(Unread) })));
    let mut state = playing();
    for day in 1..4 {
        bench.frame(&mut state, NOW + f64::from(day) * (DAY + 1.0));
        assert_eq!((bench.asked(), state.engine.found.as_deref()), (1, Some("1.0")));
    }
    // Somebody has cleared it away: then the tag alone is worth nothing.
    fs::remove_dir_all(bench.bin()).unwrap();
    bench.has(build("1.0"));
    assert_eq!(bench.ready(false).as_deref(), Ok("soloist 1.0"));
}

#[test]
fn spotify_is_asked_once_a_day_and_only_for_whom_songs_play_here() {
    let bench = Bench::new(build("1.0"));
    // Not one of these has a player that runs, and none is at the page that sets one up.
    for stage in [Stage::Unsupported, Stage::Off, Stage::NoKey, Stage::NoEngine("made up".into()), Stage::Starting] {
        let mut state = State::default();
        state.engine.stage = stage;
        bench.frame(&mut state, NOW);
        assert_eq!(bench.asked(), 0, "{:?}", state.engine.stage);
    }
    // At that page it comes while they get their key.
    let mut state = State::default();
    (state.engine.stage, state.welcome.here) = (Stage::Off, true);
    bench.has(Arc::new(|| Err(ErrorKind::HostUnreachable.into())));
    bench.frame(&mut state, NOW);
    assert_eq!((bench.asked(), &state.engine.found), (1, &None));
    bench.has(build("1.0"));
    // Unanswered, it isn't asked again at once.
    bench.frame(&mut state, NOW + RETRY - 1.0);
    assert_eq!(bench.asked(), 0);
    bench.frame(&mut state, NOW + RETRY + 1.0);
    assert_eq!((bench.asked(), state.engine.found.as_deref()), (1, Some("1.0")));
    let mut state = playing();
    for (later, asks) in [(DAY - 1.0, 0), (DAY + 1.0, 1), (DAY + RETRY + 2.0, 0)] {
        bench.frame(&mut state, NOW + RETRY + 1.0 + later);
        assert_eq!(bench.asked(), asks, "{later} s on");
    }
    // A clock that was years ahead for a while doesn't stop it for years.
    bench.frame(&mut state, NOW - 100.0 * DAY);
    assert_eq!(bench.asked(), 1);
    // One this computer can't run is no reason to download it every hour.
    bench.has(sends(200, Some("2.0"), archive(PROGRAM, "it doesn't start")));
    for (later, asks) in [(DAY + 1.0, 1), (DAY + RETRY + 2.0, 0), (2.0 * DAY + 2.0, 1)] {
        bench.frame(&mut state, NOW - 100.0 * DAY + later);
        assert_eq!((bench.asked(), state.engine.found.as_deref()), (asks, Some("1.0")), "{later} s on");
    }
}

#[test]
fn nothing_is_let_in_that_isnt_spotify_s_whole_or_able_to_start() {
    let bench = Bench::new(build("1.0"));
    bench.ready(false).unwrap();
    let cut = |kind: ErrorKind| -> Build {
        let half = archive(PROGRAM, "soloist 2.0")[..40].to_vec();
        Arc::new(move || {
            let body = Cursor::new(half.clone()).chain(Breaks(kind));
            Ok(Reply { status: 200, length: Some(80), tag: Some("2.0".into()), body: Box::new(body) })
        })
    };
    struct Breaks(ErrorKind);
    impl Read for Breaks {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
    }
    let bad: [(Build, Problem); 9] = [
        (sends(200, Some("2.0"), archive(PROGRAM, "soloist 2.0, somebody else's")), Problem::Damaged),
        (sends(200, Some("2.0"), archive(PROGRAM, "it doesn't start")), Problem::Damaged),
        (sends(200, Some("2.0"), archive("another program", "soloist 2.0")), Problem::Damaged),
        (sends(200, Some("2.0"), b"<html>".to_vec()), Problem::Damaged),
        (sends(200, Some("2.0"), Vec::new()), Problem::Damaged),
        (sends(404, Some("2.0"), archive(PROGRAM, "soloist 2.0")), Problem::Unreachable),
        (cut(ErrorKind::ConnectionReset), Problem::Stopped),
        (cut(ErrorKind::StorageFull), Problem::NoRoom),
        (Arc::new(|| Err(ErrorKind::HostUnreachable.into())), Problem::Unreachable),
    ];
    for (index, (build, problem)) in bad.into_iter().enumerate() {
        bench.has(build);
        assert_eq!(bench.ready(true), Err(problem), "number {index}");
        assert_eq!(bench.there(), [PROGRAM], "number {index} left something lying");
        assert_eq!(bench.ready(false).as_deref(), Ok("soloist 1.0"), "number {index}");
    }
    bench.has(build("2.0"));
    assert_eq!(bench.ready(true).as_deref(), Ok("soloist 2.0"));
}

#[test]
fn a_player_past_its_days_gives_way_to_a_newer_one_where_there_is_one() {
    let bench = Bench::new(build("1.0"));
    bench.ready(false).unwrap();
    // By its tag, or by its number where a server gives it another tag or none.
    for tag in [Some("1.0"), Some("another"), None] {
        bench.has(sends(200, tag, archive(PROGRAM, "soloist 1.0")));
        assert_eq!(bench.ready(true), Err(Problem::NotNewer), "{tag:?}: the same one would be started for ever");
        // Somebody tries again, which starts what there is.
        assert_eq!(bench.ready(false).as_deref(), Ok("soloist 1.0"));
    }
    bench.has(build("2.0"));
    assert_eq!(bench.ready(true).as_deref(), Ok("soloist 2.0"));
    // One that came by itself meanwhile is there without anybody being asked.
    bench.has(build("3.0"));
    bench.frame(&mut playing(), NOW + DAY + 1.0);
    bench.asked();
    assert_eq!((bench.ready(true).as_deref(), bench.asked()), (Ok("soloist 3.0"), 0));
}

/// Its file hasn't been let go of yet. Spotify would say that it has none newer than the one that waits. On Windows each
/// of these goes on for ten seconds, and nothing in it is only Windows' own.
#[cfg(unix)]
#[test]
fn a_newer_one_that_can_t_take_its_place_yet_is_still_there() {
    let bench = Bench::new(build("1.0"));
    bench.ready(false).unwrap();
    bench.has(build("2.0"));
    bench.frame(&mut playing(), NOW + DAY + 1.0);
    bench.asked();
    // No file takes the place of a folder.
    let program = bench.bin().join(PROGRAM);
    fs::remove_file(&program).unwrap();
    fs::create_dir(&program).unwrap();
    assert_eq!((bench.ready(true), bench.asked()), (Err(Problem::Refused), 0));
    fs::remove_dir(&program).unwrap();
    assert_eq!((bench.ready(true).as_deref(), bench.asked()), (Ok("soloist 2.0"), 0));
}

/// The key is there before the download is over, that began when they opened the page.
#[test]
fn a_start_waits_for_the_download_that_is_under_way() {
    let (began, gate) = (Gate::default(), Gate::default());
    let (whole, begins, holds) = (archive(PROGRAM, "soloist 1.0"), began.clone(), gate.clone());
    let bench = Bench::new(Arc::new(move || {
        begins.open();
        holds.wait();
        Ok(Reply { status: 200, length: None, tag: Some("1.0".into()), body: Box::new(Cursor::new(whole.clone())) })
    }));
    let mut state = State::default();
    (state.engine.stage, state.welcome.here) = (Stage::Off, true);
    bench.supply.follow(&mut state, NOW, &waker().0);
    began.wait();
    let supply = bench.supply.clone();
    let start = std::thread::spawn(move || supply.ready(false, NOW, &waker().0));
    // The window goes on meanwhile.
    bench.supply.follow(&mut state, NOW, &waker().0);
    gate.open();
    assert!(start.join().unwrap().is_ok_and(|program| program.is_file()));
    assert_eq!(bench.asked(), 1);
}

/// The real server, once by hand: `cargo test -p tint-rune spotify_s_own_player -- --ignored`. It starts nothing but
/// `soloist --version`.
#[test]
#[ignore = "downloads Spotify's Soloist, eleven megabytes"]
fn spotify_s_own_player_is_downloaded_and_let_in() {
    let folder = Folder::new("real");
    let supply = Supply::new(&folder.vault(), Some(Source::spotify()));
    let began = Instant::now();
    let program = supply.ready(false, NOW, &waker().0).expect("a player");
    println!("{} after {:?}, {} bytes", program.display(), began.elapsed(), fs::metadata(&program).unwrap().len());
    let began = Instant::now();
    assert_eq!(supply.ready(true, NOW, &waker().0), Err(Problem::NotNewer));
    println!("the same one is told in {:?}", began.elapsed());
    println!("{}", fs::read_to_string(folder.0.join("Rune/Caches/Soloist/soloist.json")).unwrap());
}
