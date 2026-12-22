//! Playback on this computer: Spotify's own headless player, Soloist, which Tint
//! finds and runs but never ships. It needs an API key of the listener's.
//!
//! The rules of playback are `tint-player`'s, on the interface's thread; here is
//! only what stands behind it: which Soloist, whose key, the process and its end.

use crate::vault::Vault;
use rune::Waker;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use std::{env, fs, io, thread};
use tint_player::{CoreEvent, Engine, WebStart};
use tint_soloist::{Environment, SoloistBackend, SoloistConfig};
use tint_web::Client;
use tokio::runtime::Runtime;

/// An engine that is a program of its own.
pub trait Process: Engine + Send + Sync {
    /// The program's process while it runs: whose sound Tint listens to.
    fn id(&self) -> Option<u32>;
    /// Ends it, and waits until it is gone or `wait` has passed.
    fn end(&self, wait: Duration);
}

/// An engine ready to be started with the key it was found with.
pub struct Found {
    pub engine: Arc<dyn Process>,
    pub events: Receiver<CoreEvent>,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Engine,
    Key,
}

/// Finds an engine for this account. It reads files, so it is never called on
/// the interface's thread. Tests bring one that finds a made-up engine.
pub type Finder = Arc<dyn Fn(&Client, Option<PathBuf>, Waker) -> Result<Found, Missing> + Send + Sync>;

/// How long an engine that was told to stop is given to be gone.
const ENDING: Duration = Duration::from_secs(3);

/// Engines told to end and not yet gone. Their folder has room for one, so the
/// next engine waits for them, and so does the end of the program.
static LEAVING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

/// Ends an engine without waiting for it.
pub fn dismiss(engine: Arc<dyn Process>) {
    let (count, gone) = &LEAVING;
    *count.lock().unwrap() += 1;
    thread::spawn(move || {
        engine.end(ENDING);
        drop(engine);
        *count.lock().unwrap() -= 1;
        gone.notify_all();
    });
}

/// Forgets who Soloist is signed in as on this computer, once it has ended: `engine` if one
/// runs, and any that was told to end before. The next one has to be paired again. What it
/// downloaded stays, as on the Mac.
pub fn forget(engine: Option<Arc<dyn Process>>, vault: &Vault) {
    let kept = home(vault).map(|home| home.join(DATA));
    let (count, gone) = &LEAVING;
    *count.lock().unwrap() += 1;
    thread::spawn(move || {
        if let Some(engine) = engine {
            engine.end(ENDING);
        }
        drop(gone.wait_timeout_while(count.lock().unwrap(), ENDING, |leaving| *leaving > 1));
        // Windows gives a folder up only once the program in it has let go of it.
        let began = Instant::now();
        while let Some(kept) = &kept {
            let there = fs::remove_dir_all(kept).is_err_and(|error| error.kind() != io::ErrorKind::NotFound);
            if !there || began.elapsed() > ENDING {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        *count.lock().unwrap() -= 1;
        gone.notify_all();
    });
}

pub fn leaving() -> bool {
    *LEAVING.0.lock().unwrap() > 0
}

/// Waits until every engine told to end is gone. Never on the interface's thread.
pub fn see_out() {
    let (count, gone) = &LEAVING;
    drop(gone.wait_timeout_while(count.lock().unwrap(), ENDING, |leaving| *leaving > 0));
}

/// Where this app's Soloist keeps its things, and the folder in there with its login.
fn home(vault: &Vault) -> Option<PathBuf> {
    vault.path("Soloist")
}

const DATA: &str = "data";

/// Finds the Soloist on this computer. Its login and downloaded audio are kept
/// in this app's folder: Soloist deletes that login when it is told to log out,
/// so two apps must not share one.
pub fn soloist(vault: Vault) -> Finder {
    Arc::new(move |client, named, wake| {
        let binary = binary(named).ok_or(Missing::Engine)?;
        let key = env::var("FLOE_SOLOIST_API_KEY").ok().filter(|key| !key.trim().is_empty()).or_else(|| vault.soloist_key()).ok_or(Missing::Key)?;
        let home = home(&vault).ok_or(Missing::Engine)?;
        let config = SoloistConfig {
            binary: Some(binary),
            data_dir: Some(home.join(DATA)),
            cache_dir: Some(home.join("cache")),
            environment: Environment::Fixed(Default::default()),
            ..SoloistConfig::default()
        };
        let (engine, mut heard) = SoloistBackend::with_runtime(config, runtime().handle().clone());
        // Soloist can start one song or a whole list; a list from its fourth song is Spotify's to start.
        engine.set_remote_start(Some(Arc::new(WebStart::new(client.clone()))));
        let engine = Arc::new(engine);
        let running = Arc::downgrade(&engine);
        let (events, inbox) = mpsc::channel();
        thread::spawn(move || {
            let mut guard: Option<(u32, Option<Guard>)> = None;
            while let Some(event) = heard.blocking_recv() {
                // It speaks once it runs, and again after it was started anew.
                let id = running.upgrade().and_then(|engine| engine.process_id());
                if let Some(id) = id && guard.as_ref().is_none_or(|(guarded, _)| *guarded != id) {
                    guard = Some((id, Guard::over(id)));
                }
                if events.send(event).is_err() {
                    break;
                }
                wake();
            }
        });
        Ok(Found { engine, events: inbox, key })
    })
}

/// Everywhere Soloist may be: where the listener said, then where Homebrew and
/// its installer put it.
pub fn binary(named: Option<PathBuf>) -> Option<PathBuf> {
    let variables = ["FLOE_SOLOIST_PATH", "TINT_SOLOIST_PATH"];
    let mut places: Vec<PathBuf> = named.into_iter().chain(variables.into_iter().filter_map(env::var_os).map(PathBuf::from)).collect();
    if cfg!(windows) {
        places.extend(env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Tint/Soloist")));
    } else {
        places.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        let home = env::var_os("HOME").map(PathBuf::from);
        places.extend(home.iter().flat_map(|home| ["Library/Application Support/Floe/Soloist/bin", ".local/bin"].map(|place| home.join(place))));
    }
    // A relative path would mean another file in every folder Tint is started from.
    places.into_iter().filter(|place| place.is_absolute()).find_map(|place| {
        SoloistConfig { binary: Some(place), environment: Environment::Fixed(Default::default()), ..SoloistConfig::default() }.find_binary()
    })
}

/// The one runtime Soloist's process and socket are served on. It outlives every
/// engine: an engine's last task is seeing its process out.
fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("soloist")
            .enable_all()
            .build()
            .expect("a thread for Soloist")
    })
}

/// Ends Soloist where Tint went without doing so, in a crash or by a Force Quit: it would play
/// on with nobody left to stop it. A shell waits at one end of a pipe whose other end only Tint
/// has, and which closes with Tint however that ends. On Windows Soloist runs in a job, which
/// is the same thing without the shell.
struct Guard(Child);

impl Guard {
    /// `$0` is the process. Its number may be another's by then, so it has to be the one that
    /// was started at that time under that name, and still has to be when it is insisted on.
    const WATCH: &str = r#"
        it() { /bin/ps -o lstart= -o comm= -p "$0"; }
        was=$(it)
        read -r _
        there() { [ "$was" ] && [ "$(it)" = "$was" ]; }
        there && kill "$0" && sleep 2 && there && kill -9 "$0"
    "#;

    fn over(id: u32) -> Option<Guard> {
        if cfg!(windows) {
            return None;
        }
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", Guard::WATCH, &id.to_string()]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        shell.spawn().ok().map(Guard)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // This closes the pipe first. The shell finds Soloist gone and ends.
        let _ = self.0.wait();
    }
}

impl Process for SoloistBackend {
    fn id(&self) -> Option<u32> {
        self.process_id()
    }

    fn end(&self, wait: Duration) {
        let id = self.process_id();
        self.stop();
        gone(id, wait);
    }
}

/// Waits for process `id` to be gone. The runtime tells it to stop, insists when
/// it won't, and collects it; the process has only to live until then.
#[cfg(unix)]
fn gone(id: Option<u32>, wait: Duration) {
    let Some(id) = id.and_then(|id| libc::pid_t::try_from(id).ok()) else { return };
    let began = Instant::now();
    // SAFETY: signal 0 is never sent; asking only says whether the process is there.
    while unsafe { libc::kill(id, 0) } == 0 && began.elapsed() < wait {
        thread::sleep(Duration::from_millis(20));
    }
}

/// The runtime ends it by closing its job, and Windows takes a moment over that.
#[cfg(windows)]
fn gone(id: Option<u32>, wait: Duration) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let Some(id) = id else { return };
    // SAFETY: the handle is this function's own, asked for nothing but waiting, and closed here.
    // There is none for a process that has gone by now.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        if !process.is_null() {
            WaitForSingleObject(process, wait.as_millis() as u32);
            CloseHandle(process);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    /// What ended a made-up player, once something has.
    fn ended(player: &mut Child) -> Option<i32> {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(5) {
            if let Some(status) = player.try_wait().unwrap() {
                return status.signal();
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = player.kill();
        panic!("it plays on with nobody left to stop it");
    }

    fn player(program: &str, arguments: &[&str]) -> Child {
        Command::new(program).args(arguments).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().expect("a program every Mac has")
    }

    #[test]
    fn a_player_doesnt_outlive_a_tint_that_crashed() {
        // One that ends when it is told to, and one that won't.
        for (program, arguments, signal) in [("/bin/sleep", ["60"].as_slice(), libc::SIGTERM), ("/bin/sh", &["-c", "trap '' TERM; read -r _"], libc::SIGKILL)] {
            let mut left = player(program, arguments);
            let guard = Guard::over(left.id()).expect("a guard");
            thread::sleep(Duration::from_millis(200));
            assert!(left.try_wait().unwrap().is_none(), "{program} was ended with Tint still there");
            // The pipe closes, as it does when the process that holds it is gone.
            let guard = thread::spawn(move || drop(guard));
            assert_eq!(ended(&mut left), Some(signal), "{program}");
            guard.join().unwrap();
        }
    }

    #[test]
    fn the_guard_of_a_player_that_has_ended_leaves_everyone_alone() {
        let mut gone = player("/usr/bin/true", &[]);
        gone.wait().unwrap();
        let mut stays = player("/bin/sleep", &["60"]);
        let guards = [gone.id(), stays.id()].map(|id| Guard::over(id).expect("a guard"));
        thread::sleep(Duration::from_millis(100));
        // Ended by Tint itself, as it is on every other day.
        stays.kill().unwrap();
        stays.wait().unwrap();
        for guard in guards {
            let began = Instant::now();
            drop(guard);
            assert!(began.elapsed() < Duration::from_secs(1), "it insisted on a program that is gone");
        }
    }
}
