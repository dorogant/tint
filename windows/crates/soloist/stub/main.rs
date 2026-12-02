//! Stands in for soloist in tests/backend.rs, so the tests never start the real
//! one, which would sign in to Spotify and cut into whatever is playing. It makes
//! no sound and opens no socket of its own; the WebSocket side is played by the
//! test, and this only does what a process does: takes arguments, writes the two
//! port files, talks on stderr, stays alive and exits.
//!
//! It follows `stub.plan` in its `--data-dir`, one `step=value` a line, in order:
//!
//! | step           | what it does                                                        |
//! |----------------|---------------------------------------------------------------------|
//! | `hold=ADDR`    | connects to ADDR and keeps the connection, so the test sees the moment this process is gone |
//! | `ws=ADDR:PORT` | writes `ws.addr` and `ws.port`, as soloist does once it listens     |
//! | `stderr=TEXT`  | says TEXT on stderr                                                 |
//! | `echo_key=`    | says the API key on stderr, as an error message might               |
//! | `sleep=MS`     | waits                                                               |
//! | `orphan=MS`    | starts a process that outlives this one by MS and keeps its stderr open, as a helper soloist started would |
//! | `deaf=`        | ignores being asked to quit (Unix's SIGTERM), so only a kill ends it |
//! | `exit=CODE`    | exits                                                               |
//!
//! After the plan it waits to be killed, or for a `stub.exit` file holding an exit
//! code. It leaves `stub.args` (its arguments, one a line), `stub.pid`, and
//! `stub.stale` (whether a `ws.port` was already there when it started).

use std::fs;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio, exit};
use std::thread::sleep;
use std::time::Duration;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments == ["--version"] {
        println!("soloist 0.0.0-stub\nnot the real thing");
        return;
    }
    if arguments.len() == 2 && arguments[0] == "--linger" {
        sleep(Duration::from_millis(arguments[1].parse().expect("milliseconds")));
        return;
    }
    let value_of = |flag: &str| arguments.iter().position(|argument| argument == flag).and_then(|at| arguments.get(at + 1));
    let Some(data_dir) = value_of("--data-dir").map(PathBuf::from) else { exit(64) };
    let stale = data_dir.join("ws.port").exists();
    let plan = fs::read_to_string(data_dir.join("stub.plan")).unwrap_or_default();

    let mut held = Vec::new();
    for line in plan.lines() {
        let Some((step, value)) = line.split_once('=') else { continue };
        match step {
            "hold" => held.push(TcpStream::connect(value).expect("the test listens here")),
            "ws" => {
                let (addr, port) = value.rsplit_once(':').expect("ADDR:PORT");
                fs::write(data_dir.join("ws.addr"), format!("{addr}\n")).unwrap();
                fs::write(data_dir.join("ws.port"), format!("{port}\n")).unwrap();
            }
            "stderr" => eprintln!("{value}"),
            "echo_key" => eprintln!("error: api key {} was refused", value_of("--api-key").map_or("", String::as_str)),
            "sleep" => sleep(Duration::from_millis(value.parse().expect("milliseconds"))),
            "orphan" => {
                // Stderr is inherited, which is the point; nothing else is. It is
                // never waited for: outliving this process is what it is for.
                let myself = std::env::current_exe().unwrap();
                #[allow(clippy::zombie_processes)]
                let _orphan =
                    Command::new(myself).args(["--linger", value]).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
            }
            "deaf" => ignore_termination(),
            "exit" => exit(value.parse().expect("an exit code")),
            _ => panic!("unknown step {step}"),
        }
    }

    // Written last: a test that has seen the pid knows the rest is there too.
    fs::write(data_dir.join("stub.args"), arguments.join("\n")).unwrap();
    fs::write(data_dir.join("stub.stale"), if stale { "yes" } else { "no" }).unwrap();
    fs::write(data_dir.join("stub.pid"), std::process::id().to_string()).unwrap();

    loop {
        if let Ok(code) = fs::read_to_string(data_dir.join("stub.exit")) {
            if let Ok(code) = code.trim().parse() {
                exit(code);
            }
        }
        sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn ignore_termination() {
    // Declared here so the stub needs nothing but std.
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    const SIGTERM: i32 = 15;
    const SIG_IGN: usize = 1;
    // SAFETY: the C library's own `signal`, with its own constants for "ignore".
    unsafe { signal(SIGTERM, SIG_IGN) };
}

#[cfg(not(unix))]
fn ignore_termination() {}
