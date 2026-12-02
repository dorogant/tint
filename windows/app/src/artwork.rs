use std::path::PathBuf;
use std::sync::Arc;

use slint::{Rgba8Pixel, SharedPixelBuffer};
use tint_artwork::{ArtworkCache, CoverPalette, DiskCache, Fetch, HttpFetcher, Limits, Request};
use tint_backdrop::BackgroundConfiguration;

const COVER_PIXELS: u32 = 600;

pub struct Cover {
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub palette: BackgroundConfiguration,
}

pub struct Artwork {
    cache: ArtworkCache<Cover>,
    url: Option<String>,
    request: Option<Request>,
    generation: u64,
    delivered: bool,
}

impl Artwork {
    pub fn new(folder: Option<PathBuf>) -> Self {
        match folder {
            Some(folder) => Self::with_fetcher(DiskCache::new(HttpFetcher::new(), folder)),
            None => Self::with_fetcher(HttpFetcher::new()),
        }
    }

    fn with_fetcher(fetcher: impl Fetch) -> Self {
        let limits = Limits { cover_pixels: COVER_PIXELS, covers: 2, workers: 2, ..Limits::default() };
        let cache = ArtworkCache::with_conversion(fetcher, limits, |decoded| {
            let palette = CoverPalette::of(&decoded);
            Cover {
                pixels: SharedPixelBuffer::clone_from_slice(&decoded.pixels, decoded.width, decoded.height),
                palette: BackgroundConfiguration {
                    colors: palette.backdrop_colors().to_vec(),
                    neutral: palette.is_neutral,
                    ..BackgroundConfiguration::default()
                },
            }
        });
        Self { cache, url: None, request: None, generation: 0, delivered: false }
    }

    pub fn select(&mut self, url: Option<&str>) -> bool {
        if self.url.as_deref() == url {
            return false;
        }
        self.suspend();
        self.url = url.map(str::to_owned);
        self.delivered = false;
        true
    }

    pub fn load(&mut self, reply: impl FnOnce(u64, Option<Arc<Cover>>) + Send + 'static) {
        if self.request.is_some() || self.delivered {
            return;
        }
        let Some(url) = &self.url else { return };
        let generation = self.generation;
        self.request = Some(self.cache.image(url, COVER_PIXELS, move |cover| reply(generation, cover)));
    }

    pub fn suspend(&mut self) {
        if self.request.take().is_some() {
            self.generation += 1;
        }
    }

    pub fn accept(&mut self, generation: u64) -> bool {
        if generation != self.generation || self.request.take().is_none() {
            return false;
        }
        self.delivered = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, time::Duration};

    use tint_artwork::FetchError;

    use super::*;

    struct Fixture;

    impl Fetch for Fixture {
        fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
            Ok(include_bytes!("../../crates/artwork/tests/fixtures/encoded/vivid-100.png").to_vec())
        }
    }

    fn load(artwork: &mut Artwork) -> (u64, Arc<Cover>) {
        let (send, receive) = mpsc::channel();
        artwork.load(move |generation, cover| send.send((generation, cover)).unwrap());
        let (generation, cover) = receive.recv_timeout(Duration::from_secs(5)).unwrap();
        (generation, cover.unwrap())
    }

    #[test]
    fn prepares_pixels_and_palette_once_per_selection() {
        let mut artwork = Artwork::with_fetcher(Fixture);
        assert!(artwork.select(Some("fixture")));
        let (generation, cover) = load(&mut artwork);
        assert_eq!(cover.pixels.width(), 100);
        assert_ne!(cover.palette.colors, BackgroundConfiguration::default().colors);
        assert!(artwork.accept(generation));
        assert!(!artwork.select(Some("fixture")));
        artwork.load(|_, _| panic!("already delivered"));
        assert!(!artwork.accept(generation));
    }

    #[test]
    fn rejects_a_delayed_result_after_hiding_or_changing_tracks() {
        let mut artwork = Artwork::with_fetcher(Fixture);
        assert!(artwork.select(Some("first")));
        let (hidden, _) = load(&mut artwork);
        artwork.suspend();
        let (reopened, _) = load(&mut artwork);
        assert!(!artwork.accept(hidden));
        assert!(artwork.select(Some("second")));
        let (current, _) = load(&mut artwork);
        assert!(!artwork.accept(reopened));
        assert!(artwork.accept(current));
        assert!(artwork.select(None));
        assert!(!artwork.accept(current));
    }
}
