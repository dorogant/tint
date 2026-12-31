//! Covers for the window: what a view missed is fetched and decoded on
//! `tint-artwork`'s threads at the size it is drawn, and handed to the
//! interface's store from `poll`. Nothing is decoded on the interface's thread.

use crate::catalog;
use crate::shelf::{self, Answers};
use crate::vault::Vault;
use rune::{Pixels, Waker};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use tint_artwork::{ArtworkCache, CoverColorExtractor, CoverPalette, DiskCache, Fetch, FetchError, HttpFetcher, Image, Limits, Request, Rgb};
use tint_ui::app::State;
use tint_ui::model::{ArtId, Palette};
use tint_ui::navigation::{Route, Service, Surface};

/// Decoded pixels the window keeps: the same 48 MB the Mac gives its covers. A
/// 40-point row cover on a Retina display is 26 KB, so this is some 1,800 rows.
const BUDGET: usize = 48 * 1024 * 1024;

/// The longest side asked for. Now Playing's disc on a 2x display is under this.
const LARGEST: u32 = 1280;

/// How much of what was fetched stays on the disk. A cover in a row is some 5 KB and one in a
/// tile some 20, so it is the covers of a large library and of a year's strolls beside it.
const KEPT: u64 = 150 * 1024 * 1024;

/// Where covers come from: the network, and from then on this computer. They never change.
pub enum Source {
    Kept(DiskCache<HttpFetcher>),
    /// By a window that keeps nothing.
    Fetched(HttpFetcher),
}

impl Source {
    pub fn new(vault: &Vault) -> Source {
        match vault.cache(shelf::COVERS) {
            Some(folder) => Source::Kept(DiskCache::with_capacity(HttpFetcher::new(), folder, KEPT)),
            None => Source::Fetched(HttpFetcher::new()),
        }
    }
}

impl Fetch for Source {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        match self {
            Source::Kept(kept) => kept.fetch(url),
            Source::Fetched(fetched) => fetched.fetch(url),
        }
    }
}

/// One source for the covers, for their colours and for the system's panel. The address of a song
/// Soloist plays is the same for all three, and all are asked for in the same poll: with a source each,
/// every new cover was downloaded anew for each, over a connection of its own. Whoever asks for an
/// address that is on its way waits for that answer. So a download that fails now fails for them all,
/// and the window leaves it alone for `RETRY`.
struct Shared<F>(Arc<Once<F>>);

struct Once<F> {
    source: F,
    /// What is being fetched now. Held for a look only, never while fetching: other addresses don't wait.
    flights: Mutex<HashMap<String, Arc<Flight>>>,
}

/// One address on its way, and what came of it.
#[derive(Default)]
struct Flight {
    landed: Mutex<Option<Result<Vec<u8>, FetchError>>>,
    news: Condvar,
}

/// Hands on what came and takes the flight off the list, when it goes: also when the source panics.
/// `tint-artwork` catches that, and whoever waits here would otherwise wait for ever.
struct Landing<'a, F> {
    once: &'a Once<F>,
    url: &'a str,
    flight: Arc<Flight>,
    came: Result<Vec<u8>, FetchError>,
}

/// Nothing panics while it holds one of these, and what is in them would be whole if it did.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<F> Drop for Landing<'_, F> {
    fn drop(&mut self) {
        let came = std::mem::replace(&mut self.came, Ok(Vec::new()));
        *lock(&self.flight.landed) = Some(came);
        self.flight.news.notify_all();
        // By now the file is on the disk, for whoever asks from here on.
        lock(&self.once.flights).remove(self.url);
    }
}

impl<F> Shared<F> {
    fn new(source: F) -> Shared<F> {
        Shared(Arc::new(Once { source, flights: Mutex::default() }))
    }
}

impl<F> Clone for Shared<F> {
    fn clone(&self) -> Shared<F> {
        Shared(self.0.clone())
    }
}

impl<F: Fetch> Fetch for Shared<F> {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let mut flights = lock(&self.0.flights);
        if let Some(flight) = flights.get(url).cloned() {
            drop(flights);
            let landed = flight.news.wait_while(lock(&flight.landed), |landed| landed.is_none());
            let landed = landed.unwrap_or_else(PoisonError::into_inner);
            return landed.clone().unwrap_or_else(|| Err(FetchError::Failed("nothing came".into())));
        }
        let flight = Arc::<Flight>::default();
        flights.insert(url.to_owned(), flight.clone());
        drop(flights);
        let mut landing = Landing { once: &self.0, url, flight, came: Err(FetchError::Failed("the source panicked".into())) };
        landing.came = self.0.source.fetch(url);
        landing.came.clone()
    }
}

/// So many covers of the first page are had ready for the next start, the largest first. It has
/// some forty, and the sidebar as many rows as there are playlists.
const READY: usize = 150;

/// How long a cover that didn't load is left alone, in seconds of the app
/// clock. Every view build misses it again; without a pause each would fetch.
const RETRY: f64 = 30.0;

/// Covers that come within so long of one another share a view build, in seconds of the app clock.
/// Each is a build of the whole page: in a long list scrolled for the first time on a Windows laptop
/// 505 pictures of 622 had one, for a cover or two. One that is there before its row is
/// (`Artwork::ready`) needs none.
const TOGETHER: f64 = 0.05;

/// The side the colours are read from, as on the Mac.
const SWATCH: u32 = 96;

enum Arrived {
    Cover(ArtId, u32, Option<Pixels>),
    /// None when the cover didn't load, which says nothing of its colours.
    Colors(ArtId, Option<Option<Palette>>),
}

pub struct Covers {
    /// The one the two caches share, for the panel, which wants a cover's file.
    source: Arc<dyn Fetch>,
    covers: ArtworkCache<Pixels>,
    /// Their own cache: its "image" is a few numbers, read once on a worker.
    palettes: ArtworkCache<Option<Palette>>,
    /// Covers on their way, each with the view build that last wanted it.
    /// Dropping a `Request` says the cover is no longer wanted.
    loading: HashMap<ArtId, (Request, u64)>,
    reading: HashMap<ArtId, Request>,
    /// Covers that didn't load, and when they may be tried again.
    failed: HashMap<ArtId, f64>,
    /// Covers whose colours aren't there to be read, so they aren't asked for at every
    /// poll, and until when: one that didn't load is tried again.
    colourless: HashMap<ArtId, f64>,
    /// The next song's, which no view draws yet.
    next: Option<ArtId>,
    /// Covers have come that no view has been asked for yet: how many had been built by then, and
    /// until when others are waited for.
    unseen: Option<(u64, f64)>,
    first: FirstPage,
    arrived: Receiver<Arrived>,
    arrivals: Sender<Arrived>,
    wake: Waker,
}

/// What Home is drawn with, for the next start.
#[derive(Default)]
struct FirstPage {
    covers: Vec<(ArtId, u32)>,
    /// The view build it has been open since.
    since: Option<u64>,
    /// The one it was last looked at after.
    build: u64,
}

/// The middle of a picture that isn't square, as the Mac's views crop it. A video's
/// still is wide, and the whole of it in a cover's place would be squeezed.
fn square(image: Image) -> Image {
    let (width, height) = (image.width as usize, image.height as usize);
    if width == height {
        return image;
    }
    let side = width.min(height);
    let (left, top) = ((width - side) / 2, (height - side) / 2);
    let rows = image.pixels.chunks_exact(width * 4).skip(top).take(side);
    Image { width: side as u32, height: side as u32, pixels: rows.flat_map(|row| &row[left * 4..][..side * 4]).copied().collect() }
}

fn swatch(image: &Image) -> Option<Palette> {
    let cover = CoverPalette::from(&CoverColorExtractor::colors(image)?);
    let packed = |color: Rgb| {
        let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
        channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b)
    };
    Some(Palette {
        colors: [0, 1, 2, 3].map(|index| packed(cover.colors[index])),
        accent: packed(cover.highlight),
        neutral: cover.is_neutral,
    })
}

impl Covers {
    /// `fetch` makes the fetcher the two caches share.
    pub fn new<F: Fetch>(fetch: impl FnOnce() -> F, wake: Waker) -> Covers {
        let source = Shared::new(fetch());
        let (arrivals, arrived) = mpsc::channel();
        // It hands them over and keeps none: the window's own store knows what is on screen. While both
        // kept 48 MB, by other rules and so other covers, they came to 113 MB after fourteen pages.
        let none = Limits { memory_bytes: 0, covers: 0, ..Limits::default() };
        // A JPEG is opaque, so its premultiplied pixels are the straight ones Rune takes.
        let covers = ArtworkCache::with_conversion(source.clone(), none, |image| {
            let image = square(image);
            Pixels::from_rgba(image.width, image.height, image.pixels)
        });
        let one = Limits { workers: 1, ..Limits::default() };
        let palettes = ArtworkCache::with_conversion(source.clone(), one, |image| swatch(&image));
        Covers {
            source: Arc::new(source),
            covers,
            palettes,
            loading: HashMap::new(),
            reading: HashMap::new(),
            failed: HashMap::new(),
            colourless: HashMap::new(),
            next: None,
            unseen: None,
            first: FirstPage::default(),
            arrived,
            arrivals,
            wake,
        }
    }

    /// The ones this computer keeps. What the first page was drawn with the last time is being
    /// decoded from then on, so it is there as soon as there is a window to draw it in. On a
    /// Windows laptop the names stood there for up to 0.45 s before the last of the covers did.
    /// Reads files, so not on the interface's thread.
    pub fn kept(vault: &Vault, wake: Waker) -> Covers {
        let source = vault.clone();
        let mut covers = Covers::new(move || Source::new(&source), wake);
        let mut page = shelf::first_page(vault);
        // Another song may have come on the bar since that page was drawn.
        let song = Answers::of(vault).and_then(|answers| answers.song());
        if let Some(cover) = song.and_then(|song| song.left.track.art.zip(song.side))
            && page.iter().all(|(id, _)| *id != cover.0)
        {
            page.push(cover);
        }
        covers.prepare(page);
        covers
    }

    /// Where they come from, for the file of one. It may take as long as a download, so never ask it on
    /// the interface's thread.
    pub fn source(&self) -> Arc<dyn Fetch> {
        self.source.clone()
    }

    /// Has these ready before any view asks for them. One that the first two view builds have no
    /// use for is dropped.
    pub fn prepare(&mut self, page: Vec<(ArtId, u32)>) {
        for (id, side) in &page {
            self.load(id.clone(), *side, 0);
        }
        self.first.covers = page;
    }

    /// The covers Home is drawn with, when all of them are there and they are others than the last
    /// time.
    pub fn first_page(&mut self, state: &State) -> Option<&[(ArtId, u32)]> {
        let nav = &state.nav;
        if nav.service() != Service::Spotify || nav.surface() != Surface::Library || nav.current() != &Route::Home {
            self.first.since = None;
            return None;
        }
        let build = state.art.builds();
        let since = *self.first.since.get_or_insert(build);
        // The build that was under way as Home opened may have been of the page before.
        if build < since + 2 || build == self.first.build || !self.loading.is_empty() {
            return None;
        }
        self.first.build = build;
        let mut covers = state.art.on_screen();
        covers.sort_by_key(|(_, side)| std::cmp::Reverse(*side));
        covers.truncate(READY);
        if covers == self.first.covers {
            return None;
        }
        self.first.covers = covers;
        Some(&self.first.covers)
    }

    /// The song with this cover comes next. The cover is had ready as large as the one of the
    /// song that is on, and its colours with it.
    pub fn expect(&mut self, next: Option<ArtId>) {
        self.next = next;
    }

    /// Asks for what the views missed and takes in what has been decoded. True
    /// when a view has something new to draw.
    pub fn poll(&mut self, state: &mut State) -> bool {
        let now = state.now;
        self.failed.retain(|_, until| *until > now);
        self.colourless.retain(|_, until| *until > now);
        let playing = state.player.track.as_ref().and_then(|track| track.art.clone());
        let mut wanted = state.art.take_wanted();
        let build = state.art.builds();
        if let Some((next, side)) = self.next.clone().zip(playing.as_ref().and_then(|playing| state.art.side(playing)))
            && state.art.side(&next).is_none_or(|has| has < side)
            && !self.loading.contains_key(&next)
        {
            wanted.push((next, side));
        }
        for (id, pixels) in wanted {
            if let Some((_, seen)) = self.loading.get_mut(&id) {
                *seen = build;
                continue;
            }
            if !self.failed.contains_key(&id) {
                self.load(id, pixels, build);
            }
        }
        // A cover two view builds have gone without was scrolled past: a fling
        // through a long list would otherwise fetch every cover it crossed.
        self.loading.retain(|id, (_, seen)| *seen + 1 >= build || Some(id) == self.next.as_ref());
        // The backdrop is mixed from the playing cover's colours.
        for id in playing.into_iter().chain(self.next.clone()) {
            if state.art.palette(&id).is_some() || self.reading.contains_key(&id) || self.colourless.contains_key(&id) {
                continue;
            }
            match catalog::source(&id, SWATCH) {
                Some(url) => {
                    let (arrivals, wake, key) = (self.arrivals.clone(), self.wake.clone(), id.clone());
                    let request = self.palettes.image(url, SWATCH, move |colors| {
                        if arrivals.send(Arrived::Colors(key, colors.map(|colors| *colors))).is_ok() {
                            wake();
                        }
                    });
                    self.reading.insert(id, request);
                }
                None => {
                    self.colourless.insert(id, f64::INFINITY);
                }
            }
        }
        let (mut changed, mut came, mut news) = (false, false, false);
        while let Ok(arrived) = self.arrived.try_recv() {
            match arrived {
                Arrived::Cover(id, side, Some(pixels)) => {
                    self.loading.remove(&id);
                    // None comes any larger, and a view with a larger place would ask for it for ever.
                    news |= state.art.insert_sized(id, pixels, if side == LARGEST { u32::MAX } else { side });
                    came = true;
                }
                Arrived::Cover(id, _, None) => {
                    self.loading.remove(&id);
                    self.failed.insert(id, now + RETRY);
                }
                Arrived::Colors(id, Some(Some(palette))) => {
                    self.reading.remove(&id);
                    state.art.set_palette(id, palette);
                    changed = true;
                }
                Arrived::Colors(id, none) => {
                    self.reading.remove(&id);
                    self.colourless.insert(id, if none.is_some() { f64::INFINITY } else { now + RETRY });
                }
            }
        }
        // A view that was built for something else has drawn those that had come by then.
        self.unseen = self.unseen.filter(|(after, _)| *after == build);
        if came {
            state.art.trim(BUDGET);
        }
        if news {
            self.unseen.get_or_insert((build, now + TOGETHER));
        }
        // Before the first view there is nothing to spare, and after the last cover nothing to wait for.
        if self.unseen.is_some_and(|(_, until)| build == 0 || self.loading.is_empty() || now >= until) {
            self.unseen = None;
            changed = true;
        }
        changed
    }

    /// When the covers that have come are to be drawn whether others come or not.
    pub fn wake_at(&self) -> Option<f64> {
        self.unseen.map(|(_, until)| until)
    }

    /// Fetches and decodes a cover, which view build `build` wanted.
    fn load(&mut self, id: ArtId, pixels: u32, build: u64) {
        let side = pixels.clamp(16, LARGEST);
        let Some(url) = catalog::source(&id, side) else {
            self.failed.insert(id, f64::INFINITY);
            return;
        };
        let (arrivals, wake, key) = (self.arrivals.clone(), self.wake.clone(), id.clone());
        let request = self.covers.image(url, side, move |cover| {
            if arrivals.send(Arrived::Cover(key, side, cover.map(|cover| (*cover).clone()))).is_ok() {
                wake();
            }
        });
        self.loading.insert(id, (request, build));
    }

    /// How many covers are on their way.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.loading.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_isnt_square_gives_its_middle() {
        let image = |width: u32, height: u32, pixels: &[u8]| Image { width, height, pixels: pixels.iter().flat_map(|pixel| [*pixel; 4]).collect() };
        assert_eq!(square(image(4, 2, &[0, 1, 2, 3, 4, 5, 6, 7])), image(2, 2, &[1, 2, 5, 6]));
        assert_eq!(square(image(2, 5, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9])), image(2, 2, &[2, 3, 4, 5]));
        assert_eq!(square(image(2, 2, &[0, 1, 2, 3])), image(2, 2, &[0, 1, 2, 3]));
    }

    /// What somebody who asked was told, and `None` if the fetch panicked.
    type Told = Option<Result<Vec<u8>, FetchError>>;

    /// Two ask for `url` while it is on its way: what each was told, and how often the source was asked.
    fn both(url: &'static str) -> ([Told; 2], usize) {
        struct Held(Mutex<Receiver<()>>, Arc<Mutex<usize>>);
        impl Fetch for Held {
            fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
                if url == "another" {
                    return Ok(b"another".to_vec());
                }
                *lock(&self.1) += 1;
                let _ = lock(&self.0).recv_timeout(std::time::Duration::from_secs(10));
                match url {
                    "fails" => Err(FetchError::Status(404)),
                    "panics" => panic!("made up"),
                    _ => Ok(url.into()),
                }
            }
        }
        let (open, held) = mpsc::channel();
        let asked = Arc::new(Mutex::new(0));
        let shared = Shared::new(Held(Mutex::new(held), asked.clone()));
        let ask = || {
            let shared = shared.clone();
            std::thread::spawn(move || shared.fetch(url))
        };
        // The list has the flight, the one who fetches has it, and then the one who waits.
        let known = |by: usize| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while lock(&shared.0.flights).get(url).map_or(0, Arc::strong_count) < by {
                assert!(std::time::Instant::now() < deadline, "{url} was never known by {by}");
                std::thread::yield_now();
            }
        };
        let first = ask();
        known(2);
        let second = ask();
        known(3);
        assert_eq!(shared.fetch("another"), Ok(b"another".to_vec()), "it waits for nobody");
        open.send(()).unwrap();
        let told = [first, second].map(|asker| asker.join().ok());
        assert!(lock(&shared.0.flights).is_empty(), "the next to ask starts anew");
        let asked = *lock(&asked);
        (told, asked)
    }

    #[test]
    fn whoever_asks_for_a_cover_on_its_way_is_told_what_came_of_it() {
        assert_eq!(both("comes"), ([Some(Ok(b"comes".to_vec())), Some(Ok(b"comes".to_vec()))], 1));
        assert_eq!(both("fails"), ([Some(Err(FetchError::Status(404))), Some(Err(FetchError::Status(404)))], 1));
        // `tint-artwork` makes a failure of the panic for the one, and the other is told of one.
        let ([first, second], asked) = both("panics");
        assert!(first.is_none() && matches!(second, Some(Err(FetchError::Failed(_)))) && asked == 1);
    }

    #[test]
    fn a_cover_is_kept_by_the_window_alone() {
        struct Small;
        impl Fetch for Small {
            fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
                Ok(crate::tests::PICTURE.to_vec())
            }
        }
        let (wakes, woken) = mpsc::channel();
        let mut covers = Covers::new(|| Small, std::sync::Arc::new(move || _ = wakes.send(())));
        let mut state = State::default();
        // One for a row and one as large as Now Playing's, which `tint-artwork` has a store of its own for.
        let wanted = [("https://covers.test/row", 40.0), ("https://covers.test/playing", 700.0)].map(|(id, side)| (ArtId::from(id), side));
        while !wanted.iter().all(|(id, side)| state.art.get(id, *side).is_some()) {
            covers.poll(&mut state);
            woken.recv_timeout(std::time::Duration::from_secs(10)).expect("both covers");
            covers.poll(&mut state);
        }
        let kept = covers.covers.usage();
        assert_eq!((kept.memory_images, kept.covers), (0, 0));
    }

    #[test]
    fn a_cover_that_was_fetched_once_needs_no_network() {
        struct Once;
        impl Fetch for Once {
            fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
                Ok(b"a picture".to_vec())
            }
        }
        let folder = std::env::temp_dir().join(format!("tint-rune-covers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let vault = Vault::at(folder.clone());
        // Nobody answers at such an address.
        let address = "https://covers.invalid/300";
        DiskCache::with_capacity(Once, vault.cache(shelf::COVERS).unwrap(), KEPT).fetch(address).unwrap();
        assert_eq!(Source::new(&vault).fetch(address).unwrap(), b"a picture");
        assert!(matches!(Source::new(&Vault::default()), Source::Fetched(_)), "a photographed window writes nothing");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
