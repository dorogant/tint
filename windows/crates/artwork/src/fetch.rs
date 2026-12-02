//! Where the bytes come from: HTTPS, and a folder of files in front of it.
//!
//! The Mac's `ArtworkCache` gives its `URLSession` a 300 MB disk cache and asks
//! it for cached data before the network, because a cover's URL never changes
//! what it shows. `DiskCache` around `HttpFetcher` is that pair.

use crate::cache::{Fetch, FetchError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// No cover is near this; a reply that is, isn't one.
const LARGEST_COVER: u64 = 16 * 1024 * 1024;

/// Covers over HTTPS, encrypted by the operating system's own TLS (SChannel on
/// Windows, Secure Transport on a Mac) and trusted by its own certificates, so
/// no cryptography is compiled into Tint. Connections are kept for the next
/// cover from the same host and closed when idle.
pub struct HttpFetcher {
    agent: ureq::Agent,
}

impl HttpFetcher {
    pub fn new() -> HttpFetcher {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            // Covers are only ever served over HTTPS; nothing else is followed to.
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(30)))
            .build();
        HttpFetcher { agent: config.new_agent() }
    }
}

impl Default for HttpFetcher {
    fn default() -> HttpFetcher {
        HttpFetcher::new()
    }
}

impl Fetch for HttpFetcher {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let failed = |error: ureq::Error| match error {
            ureq::Error::StatusCode(status) => FetchError::Status(status),
            other => FetchError::Failed(other.to_string()),
        };
        let mut response = self.agent.get(url).call().map_err(failed)?;
        // 4xx and 5xx are errors already; this leaves what the Mac accepts.
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(FetchError::Status(status));
        }
        response.body_mut().with_config().limit(LARGEST_COVER).read_to_vec().map_err(failed)
    }
}

/// Keeps what `inner` fetched as files in `directory`, and answers from them
/// first. When the files pass `capacity` the least recently used go, down to
/// four fifths of it, so that tidying isn't needed again at the next cover.
pub struct DiskCache<F> {
    inner: F,
    directory: PathBuf,
    capacity: u64,
    /// Bytes in the folder, once it has been counted.
    stored: Mutex<Option<u64>>,
    unique: AtomicU64,
}

impl<F: Fetch> DiskCache<F> {
    /// The Mac keeps 300 MB.
    pub const CAPACITY: u64 = 300 * 1024 * 1024;

    /// `directory` is made when the first cover is kept.
    pub fn new(inner: F, directory: impl Into<PathBuf>) -> DiskCache<F> {
        DiskCache::with_capacity(inner, directory, Self::CAPACITY)
    }

    pub fn with_capacity(inner: F, directory: impl Into<PathBuf>, capacity: u64) -> DiskCache<F> {
        DiskCache { inner, directory: directory.into(), capacity, stored: Mutex::new(None), unique: AtomicU64::new(0) }
    }

    /// One file per URL, named by two 64-bit hashes of it: FNV-1a, which is the
    /// same on every machine and in every version, unlike the standard hasher.
    fn path(&self, url: &str) -> PathBuf {
        let hash = |seed: u64| url.bytes().fold(seed, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3));
        self.directory.join(format!("{:016x}{:016x}", hash(0xcbf29ce484222325), hash(0x84222325cbf29ce4)))
    }

    fn keep(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.directory)?;
        // Written beside and renamed, so a cover half written is never read.
        let partial = path.with_extension(format!("{}-{}", std::process::id(), self.unique.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&partial, bytes)?;
        std::fs::rename(&partial, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&partial);
        })?;
        let mut stored = self.stored.lock().unwrap_or_else(|e| e.into_inner());
        let total = match *stored {
            Some(total) => total + bytes.len() as u64,
            None => self.files().iter().map(|(_, size, _)| size).sum(),
        };
        *stored = Some(if total > self.capacity { self.tidy() } else { total });
        Ok(())
    }

    fn files(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        let Ok(entries) = std::fs::read_dir(&self.directory) else { return Vec::new() };
        entries
            .flatten()
            .filter_map(|entry| {
                let metadata = entry.metadata().ok().filter(|m| m.is_file())?;
                Some((entry.path(), metadata.len(), metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
            })
            .collect()
    }

    /// Removes the files used longest ago; returns the bytes left.
    fn tidy(&self) -> u64 {
        let mut files = self.files();
        files.sort_by_key(|(_, _, used)| *used);
        let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
        for (path, size, _) in files {
            if total <= self.capacity / 5 * 4 {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
        total
    }
}

impl<F: Fetch> Fetch for DiskCache<F> {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let path = self.path(url);
        if let Ok(bytes) = std::fs::read(&path) {
            // A file's date is when it was last wanted; a day's precision is
            // enough to choose what goes, and spares a write for every read.
            let stale = std::fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > Duration::from_secs(24 * 60 * 60)));
            if stale {
                let _ = std::fs::File::options().write(true).open(&path).and_then(|file| file.set_modified(SystemTime::now()));
            }
            return Ok(bytes);
        }
        let bytes = self.inner.fetch(url)?;
        // A cover that can't be kept is still a cover.
        let _ = self.keep(&path, &bytes);
        Ok(bytes)
    }
}
