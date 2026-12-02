//! A few lines about what the app did, written to the file named by `TINT_LOG`.
//! A release build has no console on Windows, and the only Windows machine this
//! runs on during development is GitHub's, so the file is how a run gets read.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static FILE: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

pub fn note(line: &str) {
    let start = *START.get_or_init(Instant::now);
    let file = FILE.get_or_init(|| {
        let path = std::env::var_os("TINT_LOG")?;
        OpenOptions::new().create(true).append(true).open(path).ok().map(Mutex::new)
    });
    if let Some(file) = file
        && let Ok(mut file) = file.lock()
    {
        let _ = writeln!(file, "{:8.3} {line}", start.elapsed().as_secs_f32());
    }
}
