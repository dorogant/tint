//! Starting soloist and making sure it ends: its arguments, the API key kept out
//! of everything written down, no console window, and on Windows a Job Object so
//! it can't outlive Tint.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::process::{Child, Command};
use tokio::time::timeout;

/// The name Tint's device goes by in Spotify Connect.
pub const DEVICE_NAME: &str = "Tint";

/// How long soloist gets to leave on its own after being asked to. Unix only:
/// Windows has no way to ask a process without a window or a console.
#[cfg(unix)]
const TERMINATE_GRACE: Duration = Duration::from_secs(2);
/// How long to wait for a killed soloist to be gone. The next one isn't started
/// before this one has left, so a kill that never lands must not hold it up for good.
const KILL_WAIT: Duration = Duration::from_secs(5);

const REDACTED: &str = "[redacted]";

/// The Soloist API key. It has to go on soloist's command line, and nowhere else:
/// this type can't be printed, and everything soloist says passes through `redact`.
pub(crate) struct ApiKey(String);

impl ApiKey {
    pub(crate) fn new(key: &str) -> ApiKey {
        ApiKey(key.to_owned())
    }

    /// `text` without the key in it.
    pub(crate) fn redact(&self, text: &str) -> String {
        if self.0.is_empty() { text.to_owned() } else { text.replace(&self.0, REDACTED) }
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

/// Everything one start of soloist needs.
#[derive(Debug)]
pub(crate) struct Launch {
    pub(crate) binary: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) cache_dir: PathBuf,
    pub(crate) api_key: Arc<ApiKey>,
    /// 0…100.
    pub(crate) initial_volume: u8,
}

impl Launch {
    /// The same flags as the Mac app passes. Port 0 has soloist pick a free port,
    /// which it then writes into its data directory.
    pub(crate) fn arguments(&self) -> Vec<OsString> {
        vec![
            "--device-name".into(),
            DEVICE_NAME.into(),
            "--api-key".into(),
            self.api_key.0.as_str().into(),
            "--data-dir".into(),
            self.data_dir.clone().into_os_string(),
            "--cache-dir".into(),
            self.cache_dir.clone().into_os_string(),
            "--cache-size".into(),
            "1024".into(),
            "--initial-volume".into(),
            self.initial_volume.to_string().into(),
            "--ws".into(),
            "127.0.0.1:0".into(),
        ]
    }

    /// The command line for a log, without the key.
    pub(crate) fn describe(&self) -> String {
        let mut line = self.binary.display().to_string();
        for argument in self.arguments() {
            line.push(' ');
            line.push_str(&self.api_key.redact(&argument.to_string_lossy()));
        }
        line
    }

    /// The data directory is the user's alone: it holds the Spotify login.
    pub(crate) fn prepare_directories(&self) -> io::Result<()> {
        let mut private = std::fs::DirBuilder::new();
        private.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
        private.create(&self.data_dir)?;
        std::fs::create_dir_all(&self.cache_dir)
    }

    pub(crate) fn command(&self) -> Command {
        let mut command = hidden(&self.binary);
        command.args(self.arguments()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        command
    }
}

/// A command whose child is killed if Tint drops it, and which opens no console
/// window on Windows, where one would otherwise flash up beside Tint each time.
pub(crate) fn hidden(binary: &std::path::Path) -> Command {
    let mut command = Command::new(binary);
    command.kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    command
}

/// The code soloist left with. Killed by a signal, it has none; the signal's number
/// is given negated so it can't pass for a real code such as 10.
pub(crate) fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return -signal;
    }
    status.code().unwrap_or(-1)
}

/// Ends soloist and waits until it is gone.
pub(crate) async fn end(mut child: Child, job: Option<KillOnClose>) {
    // Closing the job is what kills soloist on Windows, and anything it started.
    #[cfg(windows)]
    drop(job);
    #[cfg(not(windows))]
    let _ = job;
    #[cfg(unix)]
    {
        if let Some(pid) = child.id() {
            // SAFETY: `kill` only takes numbers. `id()` is `Some` until the child
            // has been reaped, so the pid still names soloist and no other process.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
        }
        if timeout(TERMINATE_GRACE, child.wait()).await.is_ok() {
            return;
        }
    }
    // An error here means it is already on its way out, which `wait` then sees.
    let _ = child.start_kill();
    let _ = timeout(KILL_WAIT, child.wait()).await;
}

/// Holds soloist in a Windows Job Object that kills its processes when the last
/// handle to it closes. Windows closes that handle when Tint ends, however it
/// ends: a crash, Task Manager, a forced update. Elsewhere there is no such thing
/// without a helper process, and `kill_on_drop` is all a child gets.
#[cfg(not(windows))]
pub(crate) struct KillOnClose;

#[cfg(not(windows))]
impl KillOnClose {
    pub(crate) fn adopt(_child: &Child) -> io::Result<KillOnClose> {
        Ok(KillOnClose)
    }
}

#[cfg(windows)]
pub(crate) use job::KillOnClose;

#[cfg(windows)]
mod job {
    use std::io;
    use tokio::process::Child;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    pub(crate) struct KillOnClose(HANDLE);

    // SAFETY: a job handle is a reference to a kernel object. It belongs to the
    // process, not to a thread, and may be closed from any of them.
    unsafe impl Send for KillOnClose {}

    impl KillOnClose {
        /// Soloist is already running by now, so for an instant it is outside the
        /// job. Starting it suspended would close that gap, but std can't resume
        /// the thread afterwards; a Tint that dies within that instant is not a
        /// case worth an undocumented call.
        pub(crate) fn adopt(child: &Child) -> io::Result<KillOnClose> {
            let process = child.raw_handle().ok_or_else(|| io::Error::other("soloist has already exited"))?;
            // SAFETY: both pointers may be null: no security attributes, no name.
            let job = KillOnClose(unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) });
            if job.0.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `limits` is the structure this information class takes, alive
            // for the call, and the length passed is its own.
            let limited = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if limited == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: both handles are open: the job just above, the process for
            // as long as `child` is borrowed.
            if unsafe { AssignProcessToJobObject(job.0, process as HANDLE) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }

    impl Drop for KillOnClose {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the handle is this value's own and is closed only here.
                unsafe { CloseHandle(self.0) };
            }
        }
    }
}

// MARK: - What soloist says on stderr

/// How much of soloist's stderr is kept: enough for its last line.
const TAIL_CHARACTERS: usize = 600;

/// Adds to the kept end of soloist's stderr. The key is taken out here, before
/// anything is cut, so no part of it can be left at the front of the tail.
pub(crate) fn append_tail(tail: &mut String, chunk: &str, key: &ApiKey) {
    tail.push_str(chunk);
    let redacted = key.redact(tail);
    let excess = redacted.chars().count().saturating_sub(TAIL_CHARACTERS);
    *tail = redacted.chars().skip(excess).collect();
}

/// The last thing soloist said, which is its reason when it gives up.
pub(crate) fn stderr_hint(tail: &str) -> Option<String> {
    tail.split(['\n', '\r']).map(str::trim).rfind(|line| !line.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "made-up-key-0123456789";

    fn launch() -> Launch {
        Launch {
            binary: PathBuf::from("soloist"),
            data_dir: PathBuf::from("data"),
            cache_dir: PathBuf::from("cache"),
            api_key: Arc::new(ApiKey::new(KEY)),
            initial_volume: 50,
        }
    }

    #[test]
    fn the_flags_are_the_mac_apps() {
        let arguments: Vec<String> = launch().arguments().iter().map(|argument| argument.to_string_lossy().into_owned()).collect();
        assert_eq!(
            arguments,
            [
                "--device-name", "Tint", "--api-key", KEY, "--data-dir", "data", "--cache-dir", "cache", "--cache-size", "1024",
                "--initial-volume", "50", "--ws", "127.0.0.1:0",
            ]
        );
    }

    #[test]
    fn the_key_is_never_written_down() {
        let launch = launch();
        assert_eq!(
            launch.describe(),
            "soloist --device-name Tint --api-key [redacted] --data-dir data --cache-dir cache --cache-size 1024 \
             --initial-volume 50 --ws 127.0.0.1:0"
        );
        assert!(!format!("{launch:?}").contains(KEY));
        assert!(!format!("{:?}", launch.api_key).contains(KEY));

        let key = ApiKey::new(KEY);
        assert_eq!(key.redact(&format!("error: api key {KEY} was refused ({KEY})")), "error: api key [redacted] was refused ([redacted])");
        assert_eq!(ApiKey::new("").redact("nothing to hide"), "nothing to hide");
    }

    #[test]
    fn the_tail_keeps_the_end_and_never_the_key() {
        let key = ApiKey::new(KEY);
        let mut tail = String::new();
        append_tail(&mut tail, &"x".repeat(TAIL_CHARACTERS + 50), &key);
        assert_eq!(tail.chars().count(), TAIL_CHARACTERS);

        // Split across two reads, with enough after it to push its start out.
        let (front, back) = KEY.split_at(7);
        append_tail(&mut tail, &format!("\nkey {front}"), &key);
        append_tail(&mut tail, &format!("{back} refused\n{}", "é".repeat(TAIL_CHARACTERS - 30)), &key);
        assert_eq!(tail.chars().count(), TAIL_CHARACTERS);
        assert!(!tail.contains(back) && !tail.contains(front), "{tail}");
        assert!(tail.ends_with('é'));
    }

    #[test]
    fn the_hint_is_the_last_line_that_says_something() {
        assert_eq!(stderr_hint("starting\r\n  Invalid API key  \r\n\r\n   \n").as_deref(), Some("Invalid API key"));
        assert_eq!(stderr_hint("one line"), Some("one line".into()));
        assert_eq!(stderr_hint(" \n\t\n"), None);
        assert_eq!(stderr_hint(""), None);
    }
}
