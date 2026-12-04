//! A few lines about what the app did: `tint.log` beside its settings, started
//! afresh each run (the run before is kept as `tint.previous.log`), or the file
//! named by `TINT_LOG`. A release build has no
//! console on Windows and nobody developing this has a Windows PC, so the file is
//! how a run gets read, on GitHub's machine or sent back by whoever hit a problem.
//! Nothing secret goes in it: never the API key.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static FILE: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

/// Call once, before the first `note`. `usual` is where the log goes when
/// `TINT_LOG` doesn't say. `fresh` is false for a second Tint that only shows
/// the first one's window: it adds its line to the running one's log.
///
/// Every write appends. A second Tint once truncated the running one's log,
/// whose own writes then went on at their old offsets past a run of zeros.
pub fn start(usual: Option<PathBuf>, fresh: bool) {
    START.get_or_init(Instant::now);
    FILE.get_or_init(|| {
        let path = match std::env::var_os("TINT_LOG") {
            Some(named) => PathBuf::from(named),
            None => {
                let path = usual?;
                if fresh {
                    let _ = std::fs::rename(&path, path.with_file_name("tint.previous.log"));
                }
                path
            }
        };
        OpenOptions::new().create(true).append(true).open(path).ok().map(Mutex::new)
    });
}

pub fn note(line: &str) {
    let start = *START.get_or_init(Instant::now);
    if let Some(Some(file)) = FILE.get()
        && let Ok(mut file) = file.lock()
    {
        let _ = writeln!(file, "{:8.3} {line}", start.elapsed().as_secs_f32());
    }
}
