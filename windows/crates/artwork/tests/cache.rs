//! Tests/ArtworkTests.swift, and the cache's other rules. Nothing here touches
//! the network: covers come from a fetcher that counts what it is asked for.

mod common;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};
use tint_artwork::{ArtworkCache, DiskCache, Fetch, FetchError, HttpFetcher, Image, Limits, Request};

/// The cover of Tests/ArtworkTests.swift: 1024 pixels of one green, as a PNG.
fn cover() -> Vec<u8> {
    static COVER: OnceLock<Vec<u8>> = OnceLock::new();
    COVER
        .get_or_init(|| {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, 1024, 1024);
            encoder.set_color(png::ColorType::Rgb);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[51u8, 179, 102].repeat(1024 * 1024)).unwrap();
            writer.finish().unwrap();
            bytes
        })
        .clone()
}

#[derive(Default)]
struct Server {
    bytes: Vec<u8>,
    /// What to answer with, in turn; 200 once these run out.
    statuses: Mutex<VecDeque<u16>>,
    requests: Mutex<Vec<String>>,
    /// Keeps a request pending so that callers overlap.
    delay: Duration,
    /// While shut, requests wait at the door.
    shut: Mutex<bool>,
    opened: Condvar,
    waiting: AtomicUsize,
}

impl Server {
    fn new(delay: Duration) -> Arc<Server> {
        Arc::new(Server { bytes: cover(), delay, ..Default::default() })
    }

    fn request_count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    fn shut(&self, shut: bool) {
        *self.shut.lock().unwrap() = shut;
        self.opened.notify_all();
    }

    /// Waits until `count` requests stand at the shut door.
    fn until_waiting(&self, count: usize) {
        let start = Instant::now();
        while self.waiting.load(Ordering::SeqCst) < count {
            assert!(start.elapsed() < Duration::from_secs(10), "no request arrived");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

struct Fetcher(Arc<Server>);

impl Fetch for Fetcher {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let server = &self.0;
        server.requests.lock().unwrap().push(url.to_string());
        server.waiting.fetch_add(1, Ordering::SeqCst);
        let mut shut = server.shut.lock().unwrap();
        while *shut {
            shut = server.opened.wait(shut).unwrap();
        }
        drop(shut);
        server.waiting.fetch_sub(1, Ordering::SeqCst);
        std::thread::sleep(server.delay);
        match server.statuses.lock().unwrap().pop_front() {
            Some(status) if status != 200 => Err(FetchError::Status(status)),
            _ => Ok(server.bytes.clone()),
        }
    }
}

fn cache(server: &Arc<Server>) -> ArtworkCache {
    ArtworkCache::new(Fetcher(server.clone()))
}

/// Asks for an image and gives the request and where its answer will arrive.
fn ask(cache: &ArtworkCache, url: &str, pixels: u32) -> (Request, mpsc::Receiver<Option<Arc<Image>>>) {
    let (send, receive) = mpsc::channel();
    let request = cache.image(url, pixels, move |image| {
        let _ = send.send(image);
    });
    (request, receive)
}

fn width(image: &Option<Arc<Image>>) -> Option<u32> {
    image.as_ref().map(|i| i.width)
}

fn until(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// MARK: - Tests/ArtworkTests.swift

#[test]
fn all_cover_sizes_share_one_download() {
    let server = Server::new(Duration::from_millis(100));
    let cache = cache(&server);
    let url = "https://artwork.invalid/shared.png";
    let asked: Vec<_> = [96, 512, 720].into_iter().map(|pixels| ask(&cache, url, pixels)).collect();
    let images: Vec<_> = asked.iter().map(|(_, answer)| answer.recv().unwrap()).collect();
    assert_eq!(images.iter().map(width).collect::<Vec<_>>(), [Some(96), Some(512), Some(720)]);
    assert_eq!(server.request_count(), 1, "all cover sizes must share one download");
    let hit = cache.load(url, 96);
    assert!(hit.is_some() && server.request_count() == 1);
    assert!(Arc::ptr_eq(hit.as_ref().unwrap(), images[0].as_ref().unwrap()), "a hit is the image already decoded, not a copy");
    assert!(Arc::ptr_eq(&cache.cached(url, 96).unwrap(), images[0].as_ref().unwrap()));
}

#[test]
fn http_errors_do_not_enter_the_cache() {
    let server = Server::new(Duration::from_millis(10));
    server.statuses.lock().unwrap().extend([503, 200]);
    let cache = cache(&server);
    let url = "https://artwork.invalid/retry.png";
    assert!(cache.load(url, 96).is_none(), "HTTP errors must not enter the image cache");
    assert!(cache.cached(url, 96).is_none());
    assert!(cache.load(url, 96).is_some() && server.request_count() == 2);
}

#[test]
fn a_disappearing_row_does_not_cancel_the_shared_download() {
    let server = Server::new(Duration::from_millis(100));
    let cache = cache(&server);
    let url = "https://artwork.invalid/cancel.png";
    let (row, rows_answer) = ask(&cache, url, 80);
    std::thread::sleep(Duration::from_millis(20));
    let (cover, covers_answer) = ask(&cache, url, 720);
    drop(row);
    assert_eq!(width(&covers_answer.recv().unwrap()), Some(720));
    assert_eq!(server.request_count(), 1, "a disappearing row must not cancel the shared cover download");
    drop(cover);
    // The row's size was never decoded, and nobody was told about it.
    assert!(rows_answer.recv().is_err(), "a dropped request's callback is not called");
    assert!(cache.cached(url, 80).is_none(), "a size nobody waits for is not decoded");
    until("the load is forgotten", || cache.usage().loading == 0);
}

/// Playing covers (1.6 MB each) keep to a few in a cache of their own, so a
/// long session can't fill the browsing cache with them; trimming drops the
/// browsing covers and keeps the playing ones.
#[test]
fn playing_covers_keep_to_a_few_and_survive_a_trim() {
    let server = Server::new(Duration::ZERO);
    let cache = cache(&server);
    let songs: Vec<String> = (0..6).map(|i| format!("https://artwork.invalid/song-{i}.png")).collect();
    for song in &songs {
        assert_eq!(width(&cache.load(song, 720)), Some(720));
        assert_eq!(width(&cache.load(song, 96)), Some(96));
    }
    let kept = songs.iter().filter(|song| cache.cached(song, 720).is_some()).count();
    assert!(kept <= 4 && cache.cached(&songs[5], 720).is_some(), "only the last few playing covers stay decoded ({kept} kept)");
    assert!(songs.iter().all(|song| cache.cached(song, 96).is_some()), "playing covers must not push thumbnails out");
    let usage = cache.usage();
    assert_eq!((usage.covers, usage.cover_bytes, usage.memory_images, usage.memory_bytes), (4, 4 * 720 * 720 * 4, 6, 6 * 96 * 96 * 4));
    cache.trim();
    assert!(
        songs.iter().all(|song| cache.cached(song, 96).is_none()) && cache.cached(&songs[5], 720).is_some(),
        "a trim drops the browsing covers and keeps the playing one"
    );
    assert_eq!(cache.usage().memory_bytes, 0);
    assert_eq!(width(&cache.load(&songs[0], 96)), Some(96), "a trimmed cover must load again");
}

// MARK: - The rules the Swift test doesn't reach

#[test]
fn everyone_asking_for_the_same_image_shares_one_load() {
    let server = Server::new(Duration::ZERO);
    server.shut(true);
    let cache = cache(&server);
    let url = "https://artwork.invalid/same.png";
    let asked: Vec<_> = (0..5).map(|_| ask(&cache, url, 96)).collect();
    assert_eq!(cache.usage().loading, 1, "five callers, one load");
    server.until_waiting(1);
    server.shut(false);
    let images: Vec<_> = asked.iter().map(|(_, answer)| answer.recv().unwrap().unwrap()).collect();
    assert!(images.iter().all(|image| Arc::ptr_eq(image, &images[0])), "everyone gets the one decoded image");
    assert_eq!(server.request_count(), 1);
}

/// The byte budget, and that it is the least recently used image that goes:
/// asking `cached` counts as use.
#[test]
fn the_budget_evicts_the_least_recently_used() {
    let server = Server::new(Duration::ZERO);
    let thumbnail = 96 * 96 * 4;
    let cache = ArtworkCache::with_limits(Fetcher(server.clone()), Limits { memory_bytes: 3 * thumbnail, ..Limits::default() });
    for name in ["a", "b", "c"] {
        assert!(cache.load(name, 96).is_some());
    }
    assert_eq!(cache.usage().memory_bytes, 3 * thumbnail);
    assert!(cache.cached("a", 96).is_some(), "a is used again");
    assert!(cache.load("d", 96).is_some());
    assert_eq!((cache.usage().memory_images, cache.usage().memory_bytes), (3, 3 * thumbnail), "the budget holds");
    assert!(cache.cached("b", 96).is_none(), "b was used longest ago");
    // Asked in this order, c is now the one used longest ago.
    assert!(["c", "d", "a"].iter().all(|name| cache.cached(name, 96).is_some()));
    // Two sizes of one URL are two images; one image larger than the budget is not kept.
    assert!(cache.load("a", 64).is_some());
    assert_eq!(cache.usage().memory_images, 3);
    assert!(cache.cached("a", 64).is_some() && cache.cached("a", 96).is_some() && cache.cached("c", 96).is_none(), "c was the oldest by then");
    assert!(cache.load("e", 300).is_some(), "it is still delivered");
    assert!(cache.cached("e", 300).is_none() && cache.usage().memory_bytes <= 3 * thumbnail);
    // An image whose views are still on screen outlives its eviction: they hold it.
    let held = cache.load("f", 96).unwrap();
    cache.trim();
    assert_eq!(held.width, 96);
}

/// A row that scrolls past before a worker reaches it costs no fetch and no decode.
#[test]
fn what_nobody_wants_is_neither_fetched_nor_decoded() {
    let server = Server::new(Duration::ZERO);
    server.shut(true);
    let cache = ArtworkCache::with_limits(Fetcher(server.clone()), Limits { workers: 1, ..Limits::default() });
    let (first, first_answer) = ask(&cache, "first", 96);
    server.until_waiting(1);
    // The one worker is busy with `first`; these wait in the queue.
    let (passed, passed_answer) = ask(&cache, "scrolled-past", 96);
    let (stayed, stayed_answer) = ask(&cache, "stayed", 96);
    assert_eq!(cache.usage().loading, 3);
    passed.cancel();
    drop(first);
    server.shut(false);
    assert_eq!(width(&stayed_answer.recv().unwrap()), Some(96));
    drop(stayed);
    assert_eq!(*server.requests.lock().unwrap(), ["first", "stayed"], "the row that scrolled past was never fetched");
    assert!(first_answer.recv().is_err() && passed_answer.recv().is_err());
    assert!(cache.cached("first", 96).is_none(), "fetched, but nobody waited for it: not decoded");
    assert_eq!(cache.usage().loading, 0);
    // Wanted again, it loads as if for the first time.
    assert!(cache.load("scrolled-past", 96).is_some());
}

/// A request made while the same image is being asked for by someone who then
/// leaves still gets its image.
#[test]
fn a_new_caller_keeps_a_load_its_first_caller_left() {
    let server = Server::new(Duration::ZERO);
    server.shut(true);
    let cache = cache(&server);
    let (first, _) = ask(&cache, "cover", 96);
    server.until_waiting(1);
    let (second, answer) = ask(&cache, "cover", 96);
    drop(first);
    server.shut(false);
    assert_eq!(width(&answer.recv().unwrap()), Some(96));
    assert_eq!(server.request_count(), 1);
    drop(second);
}

#[test]
fn a_decoded_image_is_handed_over_at_once_on_the_callers_thread() {
    let server = Server::new(Duration::ZERO);
    let cache = cache(&server);
    assert!(cache.load("cover", 96).is_some());
    let here = std::thread::current().id();
    let called = Arc::new(AtomicUsize::new(0));
    let counter = called.clone();
    let request = cache.image("cover", 96, move |image| {
        assert!(image.is_some() && std::thread::current().id() == here);
        counter.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(called.load(Ordering::SeqCst), 1, "before `image` returns");
    drop(request);
    assert_eq!(called.load(Ordering::SeqCst), 1);
}

#[test]
fn what_is_not_an_image_is_not_kept_and_is_tried_again() {
    let server = Arc::new(Server { bytes: b"<html>gone</html>".to_vec(), ..Default::default() });
    let cache = cache(&server);
    assert!(cache.load("page", 96).is_none());
    assert!(cache.load("page", 96).is_none());
    assert_eq!(server.request_count(), 2);
    assert_eq!(cache.usage().memory_images, 0);
}

/// No threads at rest: workers end once idle, and start again when asked.
#[test]
fn workers_end_when_there_is_nothing_to_load() {
    let server = Server::new(Duration::from_millis(30));
    let cache = ArtworkCache::with_limits(Fetcher(server.clone()), Limits { workers: 3, idle: Duration::from_millis(50), ..Limits::default() });
    assert_eq!(cache.usage().workers, 0, "none until asked");
    let asked: Vec<_> = (0..8).map(|i| ask(&cache, &format!("cover-{i}"), 96)).collect();
    assert!((1..=3).contains(&cache.usage().workers), "no more than the limit: {}", cache.usage().workers);
    assert!(asked.iter().all(|(_, answer)| answer.recv().unwrap().is_some()));
    assert_eq!(server.request_count(), 8);
    until("the workers end", || cache.usage().workers == 0);
    assert!(cache.load("later", 96).is_some(), "and start again");
}

/// What the cache keeps can be the caller's own kind of image, made once on the
/// worker thread; it is budgeted at the decoded size.
#[test]
fn the_cache_can_keep_the_callers_own_image_type() {
    let server = Server::new(Duration::ZERO);
    let cache: ArtworkCache<(u32, usize)> = ArtworkCache::with_conversion(Fetcher(server.clone()), Limits::default(), |image| (image.width, image.pixels.len()));
    assert_eq!(*cache.load("cover", 200).unwrap(), (200, 200 * 200 * 4));
    assert_eq!(cache.usage().memory_bytes, 200 * 200 * 4);
    let other = cache.clone();
    assert!(other.cached("cover", 200).is_some(), "a clone is the same cache");
}

/// A callback may own another request (a view waiting for its cover and its
/// thumbnail): dropping the one drops the other, from inside the cache.
#[test]
fn a_callback_may_own_another_request() {
    let server = Server::new(Duration::ZERO);
    server.shut(true);
    let cache = cache(&server);
    let (inner, inner_answer) = ask(&cache, "thumbnail", 96);
    let outer = cache.image("cover", 720, move |_| drop(inner));
    drop(outer);
    assert!(inner_answer.recv().is_err(), "both are gone, and nothing is stuck");
    server.shut(false);
    assert!(cache.load("cover", 96).is_some());
}

/// A caller whose callback panics, and a conversion that panics, cost only themselves.
#[test]
fn a_panic_in_a_callback_does_not_stop_the_cache() {
    let server = Server::new(Duration::ZERO);
    server.shut(true);
    let cache = cache(&server);
    let _bad = cache.image("cover", 96, |_| panic!("this caller's own trouble (expected in this test)"));
    let (_good, answer) = ask(&cache, "cover", 96);
    server.until_waiting(1);
    server.shut(false);
    assert!(answer.recv().unwrap().is_some());
    assert!(cache.load("another", 96).is_some());

    let fragile: ArtworkCache<u32> = ArtworkCache::with_conversion(Fetcher(server.clone()), Limits::default(), |image| {
        assert!(image.width != 64, "this conversion's own trouble (expected in this test)");
        image.width
    });
    assert!(fragile.load("cover", 64).is_none());
    assert_eq!(fragile.load("cover", 96).as_deref(), Some(&96));
    assert_eq!(fragile.usage().loading, 0);
}

// MARK: - Fetchers

fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("tint-artwork-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// The Mac's disk cache: a cover's bytes are fetched once, ever.
#[test]
fn the_disk_cache_fetches_a_cover_once() {
    let server = Server::new(Duration::ZERO);
    let folder = folder("once");
    let disk = DiskCache::new(Fetcher(server.clone()), &folder);
    assert_eq!(disk.fetch("https://artwork.invalid/a.png").unwrap(), cover());
    assert_eq!(disk.fetch("https://artwork.invalid/a.png").unwrap(), cover());
    assert_eq!(server.request_count(), 1);
    // Another run of the app finds the file.
    let again = DiskCache::new(Fetcher(server.clone()), &folder);
    assert_eq!(again.fetch("https://artwork.invalid/a.png").unwrap(), cover());
    assert_eq!(server.request_count(), 1);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "one file, and nothing half written beside it");

    // A failure is not kept; the next try goes to the network again.
    server.statuses.lock().unwrap().extend([404]);
    assert_eq!(again.fetch("https://artwork.invalid/b.png"), Err(FetchError::Status(404)));
    assert!(again.fetch("https://artwork.invalid/b.png").is_ok());
    assert_eq!(server.request_count(), 3);

    // Behind an ArtworkCache, a trimmed cover comes back without the network.
    let cache = ArtworkCache::new(again);
    assert!(cache.load("https://artwork.invalid/a.png", 96).is_some());
    cache.trim();
    assert!(cache.load("https://artwork.invalid/a.png", 96).is_some());
    assert_eq!(server.request_count(), 3);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn the_disk_cache_keeps_to_its_capacity() {
    let server = Server::new(Duration::ZERO);
    let folder = folder("capacity");
    let size = cover().len() as u64;
    let disk = DiskCache::with_capacity(Fetcher(server.clone()), &folder, size * 5 / 2);
    let on_disk = || std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum::<u64>();
    for name in ["a", "b"] {
        disk.fetch(name).unwrap();
        // File dates on some disks are whole seconds; the order must be told apart.
        std::thread::sleep(Duration::from_millis(1100));
    }
    assert_eq!(on_disk(), size * 2);
    disk.fetch("c").unwrap();
    assert!(on_disk() <= size * 5 / 2, "over capacity, the oldest go: {} of {}", on_disk(), size * 5 / 2);
    assert_eq!(server.request_count(), 3);
    disk.fetch("c").unwrap();
    assert_eq!(server.request_count(), 3, "the newest is kept");
    disk.fetch("a").unwrap();
    assert_eq!(server.request_count(), 4, "the oldest was let go");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Without a network only refusals can be checked: the real fetcher answers
/// with an error, never a panic, for what it won't or can't fetch.
#[test]
fn the_real_fetcher_refuses_what_is_not_https() {
    let fetcher = HttpFetcher::new();
    assert!(matches!(fetcher.fetch("http://127.0.0.1:9/cover.jpg"), Err(FetchError::Failed(_))), "plain HTTP is not followed");
    assert!(matches!(fetcher.fetch("not a url"), Err(FetchError::Failed(_))));
    assert!(matches!(fetcher.fetch("https://127.0.0.1:9/cover.jpg"), Err(FetchError::Failed(_))), "nothing listens there");
    // Through the cache, that is simply no image.
    assert!(ArtworkCache::new(fetcher).load("http://127.0.0.1:9/cover.jpg", 96).is_none());
}
