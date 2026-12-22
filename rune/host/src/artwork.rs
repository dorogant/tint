//! Covers for the window: what a view missed is fetched and decoded on
//! `tint-artwork`'s threads at the size it is drawn, and handed to the
//! interface's store from `poll`. Nothing is decoded on the interface's thread.

use crate::catalog;
use rune::{Pixels, Waker};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};
use tint_artwork::{ArtworkCache, CoverColorExtractor, CoverPalette, Fetch, Image, Limits, Request, Rgb};
use tint_ui::app::State;
use tint_ui::model::{ArtId, Palette};

/// Decoded pixels the window keeps: the same 48 MB the Mac gives its covers. A
/// 40-point row cover on a Retina display is 26 KB, so this is some 1,800 rows.
const BUDGET: usize = 48 * 1024 * 1024;

/// The longest side asked for. Now Playing's disc on a 2x display is under this.
const LARGEST: u32 = 1280;

/// How long a cover that didn't load is left alone, in seconds of the app
/// clock. Every view build misses it again; without a pause each would fetch.
const RETRY: f64 = 30.0;

/// The side the colours are read from, as on the Mac.
const SWATCH: u32 = 96;

enum Arrived {
    Cover(ArtId, u32, Option<Pixels>),
    /// None when the cover didn't load, which says nothing of its colours.
    Colors(ArtId, Option<Option<Palette>>),
}

pub struct Covers {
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
    arrived: Receiver<Arrived>,
    arrivals: Sender<Arrived>,
    wake: Waker,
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
    /// `fetch` makes a fetcher for each of the two caches.
    pub fn new<F: Fetch>(fetch: impl Fn() -> F, wake: Waker) -> Covers {
        let (arrivals, arrived) = mpsc::channel();
        // A JPEG is opaque, so its premultiplied pixels are the straight ones Rune takes.
        let covers = ArtworkCache::with_conversion(fetch(), Limits::default(), |image| {
            let image = square(image);
            Pixels::from_rgba(image.width, image.height, image.pixels)
        });
        let palettes = ArtworkCache::with_conversion(fetch(), Limits { workers: 1, ..Limits::default() }, |image| swatch(&image));
        Covers {
            covers,
            palettes,
            loading: HashMap::new(),
            reading: HashMap::new(),
            failed: HashMap::new(),
            colourless: HashMap::new(),
            arrived,
            arrivals,
            wake,
        }
    }

    /// Asks for what the views missed and takes in what has been decoded. True
    /// when a view has something new to draw.
    pub fn poll(&mut self, state: &mut State) -> bool {
        let now = state.now;
        self.failed.retain(|_, until| *until > now);
        self.colourless.retain(|_, until| *until > now);
        let wanted = state.art.take_wanted();
        let build = state.art.builds();
        for (id, pixels) in wanted {
            if let Some((_, seen)) = self.loading.get_mut(&id) {
                *seen = build;
                continue;
            }
            if self.failed.contains_key(&id) {
                continue;
            }
            let side = pixels.clamp(16, LARGEST);
            let Some(url) = catalog::source(&id, side) else {
                self.failed.insert(id, f64::INFINITY);
                continue;
            };
            let (arrivals, wake, key) = (self.arrivals.clone(), self.wake.clone(), id.clone());
            let request = self.covers.image(url, side, move |cover| {
                if arrivals.send(Arrived::Cover(key, side, cover.map(|cover| (*cover).clone()))).is_ok() {
                    wake();
                }
            });
            self.loading.insert(id, (request, build));
        }
        // A cover two view builds have gone without was scrolled past: a fling
        // through a long list would otherwise fetch every cover it crossed.
        self.loading.retain(|_, (_, seen)| *seen + 1 >= build);
        // The backdrop is mixed from the playing cover's colours.
        let playing = state.player.track.as_ref().and_then(|track| track.art.clone());
        if let Some(id) = playing.filter(|id| state.art.palette(id).is_none() && !self.reading.contains_key(id) && !self.colourless.contains_key(id)) {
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
        let mut changed = false;
        while let Ok(arrived) = self.arrived.try_recv() {
            match arrived {
                Arrived::Cover(id, side, Some(pixels)) => {
                    self.loading.remove(&id);
                    state.art.insert_sized(id, pixels, side);
                    changed = true;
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
        if changed {
            state.art.trim(BUDGET);
        }
        changed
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
}
