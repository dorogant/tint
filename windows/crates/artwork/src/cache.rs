//! Port of `ArtworkCache` in Sources/Floe/Images/Artwork.swift: covers are
//! fetched once and only copies at the size they are shown are kept, so a long
//! list costs a few MB instead of one full-size bitmap per row.
//!
//! The rules are the Mac's:
//! - an image is known by its URL and the pixels it is shown at;
//! - everyone asking for the same one while it loads shares that load, and every
//!   size of one URL shares one fetch, whose bytes are dropped once decoded;
//! - whoever stops wanting an image says so by dropping its `Request`; a size
//!   nobody wants any more is not decoded, so fast scrolling doesn't decode
//!   bitmaps nobody will see. One step further than the Mac: a URL nobody wants
//!   by the time a worker reaches it is not fetched either;
//! - browsing covers share a byte budget, the least recently used going first;
//!   Now Playing's covers (600 pixels and up, 1.6 MB each) are kept apart, four
//!   at most, or thirty songs of listening would fill the budget with covers only
//!   Previous would show again;
//! - a failed load is not remembered: asking again tries again.
//!
//! It runs on plain threads, not an async runtime. The work is a blocking fetch
//! and then a decode, which is processor work that would have to leave an async
//! executor for a blocking thread anyway; the interface's thread (Slint's event
//! loop) is not in a runtime at all; and this way the crate brings no executor
//! of its own beside the one `tint-soloist` uses. Up to `Limits::workers`
//! threads exist while covers are loading and none once they have been idle for
//! `Limits::idle`. An async caller wraps `image` in a oneshot channel.

use crate::decode::{Image, downsample};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

/// Where covers come from. Tests use a fake; the app uses `HttpFetcher`,
/// usually inside a `DiskCache`.
pub trait Fetch: Send + Sync + 'static {
    /// The bytes at `url`. Called on the cache's worker threads, where it may block.
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server answered, but not with the cover (the Mac takes only 200…299).
    Status(u16),
    /// No answer: no network, a refused connection, a timeout, a bad URL.
    Failed(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Status(status) => write!(f, "HTTP {status}"),
            FetchError::Failed(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// How much the cache may keep and use. `Default` is what the Mac uses.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Bytes of decoded browsing covers. 48 MB is room for a long shelf of cards,
    /// so scrolling back doesn't decode them again; a 96-pixel row cover is 36 KB.
    pub memory_bytes: usize,
    /// How many playing covers are kept: the playing song's, the one before, the
    /// one after, and one to spare.
    pub covers: usize,
    /// From this size up an image is a playing cover, not a row or a card.
    pub cover_pixels: u32,
    /// Covers fetched and decoded at once. The Mac's URLSession opens six
    /// connections to a host; four keeps a page of covers quick and leaves cores alone.
    pub workers: usize,
    /// How long a worker thread waits for more work before it ends.
    pub idle: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { memory_bytes: 48 * 1024 * 1024, covers: 4, cover_pixels: 600, workers: 4, idle: Duration::from_secs(5) }
    }
}

/// What the cache holds now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Bytes of browsing covers, against `Limits::memory_bytes`.
    pub memory_bytes: usize,
    pub memory_images: usize,
    /// Playing covers, against `Limits::covers`, and their bytes.
    pub covers: usize,
    pub cover_bytes: usize,
    /// Images asked for and not yet delivered.
    pub loading: usize,
    /// Worker threads alive.
    pub workers: usize,
}

/// Someone waiting for an image. Dropping it says they no longer are: their
/// callback is not called (unless it is being called at that very moment, on
/// another thread), and an image nobody waits for is not decoded.
#[must_use = "dropping a Request cancels it"]
pub struct Request {
    cancel: Option<Box<dyn FnOnce() + Send>>,
}

impl Request {
    /// The same as dropping it.
    pub fn cancel(self) {}
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
    }
}

type Done<T> = Box<dyn FnOnce(Option<Arc<T>>) + Send>;

/// One size of one URL on its way, and who waits for it (Swift's `inFlight` and `waiters`).
struct Load<T> {
    pixels: u32,
    waiters: Vec<(u64, Done<T>)>,
}

struct Entry<T> {
    pixels: u32,
    image: Arc<T>,
    cost: usize,
    /// When it was last asked for, on the store's own clock.
    used: u64,
}

/// Decoded images, least recently used first out (Swift's two `NSCache`s).
struct Store<T> {
    images: HashMap<Arc<str>, Vec<Entry<T>>>,
    order: BTreeMap<u64, (Arc<str>, u32)>,
    clock: u64,
    bytes: usize,
}

impl<T> Store<T> {
    fn new() -> Store<T> {
        Store { images: HashMap::new(), order: BTreeMap::new(), clock: 0, bytes: 0 }
    }

    fn get(&mut self, url: &str, pixels: u32) -> Option<Arc<T>> {
        let (key, entries) = self.images.get_key_value(url)?;
        let key = key.clone();
        let at = entries.iter().position(|e| e.pixels == pixels)?;
        let entry = &mut self.images.get_mut(url)?[at];
        self.order.remove(&entry.used);
        self.clock += 1;
        entry.used = self.clock;
        self.order.insert(self.clock, (key, pixels));
        Some(entry.image.clone())
    }

    /// Each of these hands back what it let go, for the caller to free once the
    /// cache's lock is released: freeing megabytes under it would hold up a view
    /// asking `cached`.
    fn remove(&mut self, url: &str, pixels: u32) -> Option<Arc<T>> {
        let entries = self.images.get_mut(url)?;
        let entry = entries.iter().position(|e| e.pixels == pixels).map(|at| entries.swap_remove(at));
        if entries.is_empty() {
            self.images.remove(url);
        }
        let entry = entry?;
        self.order.remove(&entry.used);
        self.bytes -= entry.cost;
        Some(entry.image)
    }

    fn insert(&mut self, url: &Arc<str>, pixels: u32, image: Arc<T>, cost: usize, most_bytes: usize, most_images: usize) -> Vec<Arc<T>> {
        let mut gone: Vec<Arc<T>> = self.remove(url, pixels).into_iter().collect();
        self.clock += 1;
        self.images.entry(url.clone()).or_default().push(Entry { pixels, image, cost, used: self.clock });
        self.order.insert(self.clock, (url.clone(), pixels));
        self.bytes += cost;
        while self.bytes > most_bytes || self.order.len() > most_images {
            let Some((url, pixels)) = self.order.first_key_value().map(|(_, oldest)| oldest.clone()) else { break };
            gone.extend(self.remove(&url, pixels));
        }
        gone
    }

}

struct State<T> {
    /// Browsing covers.
    memory: Store<T>,
    /// Now Playing's covers, apart from the browsing budget.
    covers: Store<T>,
    /// Sizes waiting for their URL's bytes (Swift's `downloads`, with who shares each).
    downloads: HashMap<Arc<str>, Vec<Load<T>>>,
    /// Sizes whose bytes have arrived and which a worker is decoding in turn.
    decoding: HashMap<Arc<str>, Vec<Load<T>>>,
    /// URLs no worker has taken yet.
    queue: VecDeque<Arc<str>>,
    workers: usize,
    idle: usize,
    next_waiter: u64,
}

struct Inner<T> {
    fetcher: Box<dyn Fetch>,
    convert: Box<dyn Fn(Image) -> T + Send + Sync>,
    limits: Limits,
    state: Mutex<State<T>>,
    work: Condvar,
}

/// Decoded covers by URL and size. Cloning gives another handle to the same cache.
///
/// `T` is what the cache keeps and hands out for a decoded image: `Image`
/// itself, or whatever `with_conversion` turns one into on the worker thread.
/// The app keeps its toolkit's shared pixel buffer, so that the cache and the
/// views on screen hold one copy between them instead of one each.
pub struct ArtworkCache<T = Image> {
    inner: Arc<Inner<T>>,
}

impl<T> Clone for ArtworkCache<T> {
    fn clone(&self) -> Self {
        ArtworkCache { inner: self.inner.clone() }
    }
}

impl ArtworkCache<Image> {
    pub fn new(fetcher: impl Fetch) -> ArtworkCache<Image> {
        ArtworkCache::with_limits(fetcher, Limits::default())
    }

    pub fn with_limits(fetcher: impl Fetch, limits: Limits) -> ArtworkCache<Image> {
        ArtworkCache::with_conversion(fetcher, limits, |image| image)
    }
}

impl<T: Send + Sync + 'static> ArtworkCache<T> {
    /// A cache that keeps `convert`'s result for each decoded image. `convert`
    /// runs on a worker thread; the image is budgeted at its own size in bytes.
    pub fn with_conversion(fetcher: impl Fetch, limits: Limits, convert: impl Fn(Image) -> T + Send + Sync + 'static) -> ArtworkCache<T> {
        let state = State {
            memory: Store::new(),
            covers: Store::new(),
            downloads: HashMap::new(),
            decoding: HashMap::new(),
            queue: VecDeque::new(),
            workers: 0,
            idle: 0,
            next_waiter: 0,
        };
        ArtworkCache {
            inner: Arc::new(Inner { fetcher: Box::new(fetcher), convert: Box::new(convert), limits, state: Mutex::new(state), work: Condvar::new() }),
        }
    }

    /// The image if it is decoded already. Never waits for a load, so a view can
    /// ask while it is being laid out.
    pub fn cached(&self, url: &str, pixels: u32) -> Option<Arc<T>> {
        let mut state = self.inner.lock();
        self.inner.store(&mut state, pixels).get(url, pixels)
    }

    /// Drops the browsing covers; the few playing ones stay. For when nobody is
    /// looking: views on screen keep the images they show, and anything
    /// scrolled back to is decoded again.
    pub fn trim(&self) {
        let dropped = std::mem::replace(&mut self.inner.lock().memory, Store::new());
        drop(dropped);
    }

    /// The image at `url`, its longer side at most `pixels`, handed to `done`
    /// when it is ready; `None` if it could not be fetched or decoded.
    ///
    /// `done` is called once: at once and on this thread if the image is decoded
    /// already, otherwise later on a worker thread (hand the result to the
    /// interface's thread from there). Keep the `Request` for as long as the
    /// image is wanted.
    pub fn image(&self, url: &str, pixels: u32, done: impl FnOnce(Option<Arc<T>>) + Send + 'static) -> Request {
        let inner = &self.inner;
        let mut state = inner.lock();
        if let Some(hit) = inner.store(&mut state, pixels).get(url, pixels) {
            drop(state);
            done(Some(hit));
            return Request { cancel: None };
        }
        let id = state.next_waiter;
        state.next_waiter += 1;
        let mut waiter: Option<(u64, Done<T>)> = Some((id, Box::new(done)));
        let mut failed = Vec::new();
        // The map's own key, so that a load is known by one string however many wait.
        let decoding = state.decoding.get_key_value(url).filter(|(_, loads)| loads.iter().any(|l| l.pixels == pixels)).map(|(key, _)| key.clone());
        let fetching = state.downloads.get_key_value(url).map(|(key, _)| key.clone());
        let key: Arc<str>;
        if let Some(found) = decoding {
            // Its bytes are here and it is being decoded: wait with the others.
            key = found;
            let loads = state.decoding.get_mut(&key).into_iter().flatten();
            loads.filter(|l| l.pixels == pixels).for_each(|l| l.waiters.extend(waiter.take()));
        } else if let Some(found) = fetching {
            // The URL is being fetched, for this size or another: share the fetch.
            key = found;
            let loads = state.downloads.entry(key.clone()).or_default();
            match loads.iter_mut().find(|l| l.pixels == pixels) {
                Some(load) => load.waiters.extend(waiter.take()),
                None => loads.push(Load { pixels, waiters: waiter.take().into_iter().collect() }),
            }
        } else {
            key = Arc::from(url);
            state.downloads.insert(key.clone(), vec![Load { pixels, waiters: waiter.take().into_iter().collect() }]);
            state.queue.push_back(key.clone());
            // A thread for it, unless enough are waiting for work already.
            if state.queue.len() > state.idle && state.workers < inner.limits.workers.max(1) {
                let worker = inner.clone();
                match std::thread::Builder::new().name("tint-artwork".into()).spawn(move || worker.work()) {
                    Ok(_) => state.workers += 1,
                    // No thread could be made and none exists to take the work: nothing will load.
                    Err(_) if state.workers == 0 => {
                        state.queue.clear();
                        failed = state.downloads.drain().flat_map(|(_, loads)| loads).flat_map(|l| l.waiters).collect();
                    }
                    Err(_) => {}
                }
            }
            inner.work.notify_one();
        }
        drop(state);
        for (_, done) in failed {
            done(None);
        }
        let inner = Arc::downgrade(inner);
        Request {
            cancel: Some(Box::new(move || {
                let Some(inner) = inner.upgrade() else { return };
                let mut state = inner.lock();
                // Only the waiter leaves. The worker drops what nobody wants when it gets there.
                let mut gone = None;
                let State { downloads, decoding, .. } = &mut *state;
                for loads in [downloads, decoding] {
                    if let Some(load) = loads.get_mut(&key).and_then(|loads| loads.iter_mut().find(|l| l.pixels == pixels)) {
                        if let Some(at) = load.waiters.iter().position(|(waiter, _)| *waiter == id) {
                            gone = Some(load.waiters.swap_remove(at));
                        }
                    }
                }
                // The callback is freed with the lock released: what it owns may
                // be another `Request`, whose own drop comes back here.
                drop(state);
                drop(gone);
            })),
        }
    }

    /// The image, waiting on this thread for it: for a caller that has a thread
    /// to wait on (never the interface's).
    pub fn load(&self, url: &str, pixels: u32) -> Option<Arc<T>> {
        let (send, receive) = mpsc::channel();
        let _request = self.image(url, pixels, move |image| {
            let _ = send.send(image);
        });
        receive.recv().ok().flatten()
    }

    pub fn usage(&self) -> Usage {
        let state = self.inner.lock();
        Usage {
            memory_bytes: state.memory.bytes,
            memory_images: state.memory.order.len(),
            covers: state.covers.order.len(),
            cover_bytes: state.covers.bytes,
            loading: state.downloads.values().chain(state.decoding.values()).map(Vec::len).sum(),
            workers: state.workers,
        }
    }
}

impl<T: Send + Sync + 'static> Inner<T> {
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        // A panic while the lock was held leaves the maps as they were: usable.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn store<'a>(&self, state: &'a mut State<T>, pixels: u32) -> &'a mut Store<T> {
        if pixels >= self.limits.cover_pixels { &mut state.covers } else { &mut state.memory }
    }

    /// A worker thread: takes URLs until there have been none for `limits.idle`.
    fn work(self: Arc<Self>) {
        // If anything below panics the thread ends; it must not stay counted, or
        // the cache would wait for a worker that is gone.
        struct Counted<'a, T: Send + Sync + 'static>(&'a Inner<T>, bool);
        impl<T: Send + Sync + 'static> Drop for Counted<'_, T> {
            fn drop(&mut self) {
                if self.1 {
                    self.0.lock().workers -= 1;
                }
            }
        }
        let mut counted = Counted(&self, true);
        loop {
            let mut state = self.lock();
            let url = loop {
                if let Some(url) = state.queue.pop_front() {
                    break url;
                }
                state.idle += 1;
                let (woken, timeout) = self.work.wait_timeout(state, self.limits.idle).unwrap_or_else(PoisonError::into_inner);
                state = woken;
                state.idle -= 1;
                if timeout.timed_out() && state.queue.is_empty() {
                    // Uncounted under the same lock that found no work, so nobody
                    // can queue a URL for a thread that is leaving.
                    state.workers -= 1;
                    counted.1 = false;
                    return;
                }
            };
            // Everyone who wanted it has gone (a row scrolled past): don't fetch it.
            if state.downloads.get(&url).is_none_or(|loads| loads.iter().all(|l| l.waiters.is_empty())) {
                state.downloads.remove(&url);
                continue;
            }
            drop(state);

            let data = catch_unwind(AssertUnwindSafe(|| self.fetcher.fetch(&url))).unwrap_or_else(|_| Err(FetchError::Failed("the fetcher panicked".into())));

            // From here a new size of this URL starts a fetch of its own, as on the
            // Mac; with a `DiskCache` that is a file read.
            let mut state = self.lock();
            let loads = state.downloads.remove(&url).unwrap_or_default();
            let sizes: Vec<u32> = loads.iter().map(|l| l.pixels).collect();
            state.decoding.entry(url.clone()).or_default().extend(loads);
            drop(state);

            for pixels in sizes {
                let mut state = self.lock();
                let wanted = state.decoding.get(&url).and_then(|loads| loads.iter().find(|l| l.pixels == pixels)).is_some_and(|l| !l.waiters.is_empty());
                if !wanted {
                    // Its callers scrolled away while the bytes came: not decoded.
                    take(&mut state.decoding, &url, pixels);
                    continue;
                }
                drop(state);

                // A decoder or a conversion that panics costs this image, not the thread.
                let decode = AssertUnwindSafe(|| {
                    let image = downsample(data.as_deref().ok()?, pixels).ok()?;
                    let cost = image.bytes();
                    Some((Arc::new((self.convert)(image)), cost))
                });
                let image = catch_unwind(decode).ok().flatten();

                let mut state = self.lock();
                let load = take(&mut state.decoding, &url, pixels);
                let mut evicted = Vec::new();
                if let Some((image, cost)) = &image {
                    let (most_bytes, most_images) =
                        if pixels >= self.limits.cover_pixels { (usize::MAX, self.limits.covers) } else { (self.limits.memory_bytes, usize::MAX) };
                    evicted = self.store(&mut state, pixels).insert(&url, pixels, image.clone(), *cost, most_bytes, most_images);
                }
                drop(state);
                drop(evicted);
                for (_, done) in load.into_iter().flat_map(|l| l.waiters) {
                    let image = image.as_ref().map(|(image, _)| image.clone());
                    // One caller's panic must not cost the others their image.
                    let _ = catch_unwind(AssertUnwindSafe(move || done(image)));
                }
            }
        }
    }
}

fn take<T>(loads: &mut HashMap<Arc<str>, Vec<Load<T>>>, url: &Arc<str>, pixels: u32) -> Option<Load<T>> {
    let sizes = loads.get_mut(url)?;
    let load = sizes.iter().position(|l| l.pixels == pixels).map(|at| sizes.swap_remove(at));
    if sizes.is_empty() {
        loads.remove(url);
    }
    load
}
