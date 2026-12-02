//! A few lines about what the app did: `tint.log` beside its settings, started
//! afresh each run, or the file named by `TINT_LOG`. A release build has no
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
/// `TINT_LOG` doesn't say.
pub fn start(usual: Option<PathBuf>) {
    START.get_or_init(Instant::now);
    FILE.get_or_init(|| {
        let mut options = OpenOptions::new();
        let path = match std::env::var_os("TINT_LOG") {
            Some(named) => {
                options.create(true).append(true);
                PathBuf::from(named)
            }
            None => {
                options.create(true).write(true).truncate(true);
                usual?
            }
        };
        options.open(path).ok().map(Mutex::new)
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
