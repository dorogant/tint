//! The small covers of the library: rows, tiles, cards, the sidebar and page
//! headers. Each is decoded at the size it is drawn at (the Mac's rule), kept in
//! one memory-bounded cache shared by every page, and handed to the interface's
//! thread when it is ready.

use std::sync::Arc;

use slint::{Rgba8Pixel, SharedPixelBuffer};
use tint_artwork::{ArtworkCache, HttpFetcher, Limits, Request};
use tint_web::Image;

/// What a cover is drawn as, in the Mac's Compact points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// The sidebar's playlists.
    Sidebar,
    /// A song's row.
    Row,
    /// Home's shortcut tiles.
    Tile,
    /// A shelf's card, an Albums cell, a search result.
    Card,
    /// A playlist's, album's or artist's header.
    Head,
}

impl Size {
    fn points(self) -> f32 {
        match self {
            Size::Sidebar => 28.0,
            Size::Row => 40.0,
            Size::Tile => 56.0,
            Size::Card => 176.0,
            Size::Head => 232.0,
        }
    }
}

pub type Pixels = SharedPixelBuffer<Rgba8Pixel>;

pub struct Thumbs {
    cache: ArtworkCache<Pixels>,
    /// Device pixels a point: 1 on a plain screen, 1.5 or 2 on a dense one.
    scale: f32,
}

impl Thumbs {
    pub fn new() -> Thumbs {
        // Half the Mac's budget: the Windows app runs beside a game. 24 MB is
        // some 650 row covers at 2x, or 130 cards.
        let limits = Limits { memory_bytes: 24 * 1024 * 1024, workers: 4, ..Limits::default() };
        let cache = ArtworkCache::with_conversion(HttpFetcher::new(), limits, |decoded| {
            SharedPixelBuffer::clone_from_slice(&decoded.pixels, decoded.width, decoded.height)
        });
        Thumbs { cache, scale: 1.0 }
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.clamp(1.0, 4.0);
    }

    /// The pixels the longer side gets at `size`.
    pub fn pixels(&self, size: Size) -> u32 {
        (size.points() * self.scale).ceil() as u32
    }

    /// The best of Spotify's sizes for `size`: the smallest that is at least as large.
    pub fn pick<'a>(&self, images: &'a [Image], size: Size) -> Option<&'a str> {
        let wanted = self.pixels(size);
        let width = |image: &Image| image.width.unwrap_or(640);
        images
            .iter()
            .filter(|image| width(image) >= wanted)
            .min_by_key(|image| width(image))
            .or_else(|| images.iter().max_by_key(|image| width(image)))
            .map(|image| image.url.as_str())
            .filter(|url| !url.is_empty())
    }

    /// The cover at once if it is decoded already.
    pub fn cached(&self, url: &str, size: Size) -> Option<Arc<Pixels>> {
        self.cache.cached(url, self.pixels(size))
    }

    /// Loads the cover and calls `ready` with it on the interface's thread.
    /// Dropping the `Request` stops waiting for it.
    pub fn load(&self, url: &str, size: Size, ready: impl FnOnce(Arc<Pixels>) + Send + 'static) -> Request {
        self.cache.image(url, self.pixels(size), move |pixels| {
            if let Some(pixels) = pixels {
                let _ = slint::invoke_from_event_loop(move || ready(pixels));
            }
        })
    }

    /// Lets go of every cover no page holds: the window went out of sight.
    pub fn trim(&self) {
        self.cache.trim();
    }
}

pub fn image(pixels: &Pixels) -> slint::Image {
    slint::Image::from_rgba8_premultiplied(pixels.clone())
}
