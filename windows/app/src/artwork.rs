use std::path::PathBuf;
use std::sync::Arc;

use slint::{Rgba8Pixel, SharedPixelBuffer};
use tint_artwork::{ArtworkCache, CoverPalette, DiskCache, Fetch, HttpFetcher, Limits, Request};
use tint_backdrop::BackgroundConfiguration;

const COVER_PIXELS: u32 = 600;

pub struct Cover {
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    /// The card's reflection in Now Playing (`reflection`). Made here, off the
    /// interface's thread, because a view can't turn, fade or round a picture.
    pub reflection: SharedPixelBuffer<Rgba8Pixel>,
    pub palette: BackgroundConfiguration,
    /// The accent and highlight, for Settings' "Accent from cover".
    pub accent: CoverPalette,
    /// The cover at 96 pixels, which the still backdrop is blurred from
    /// (`backdrop`) when the live background is off.
    pub small: tint_artwork::Image,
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
                reflection: reflection(&decoded.pixels, decoded.width, decoded.height),
                palette: BackgroundConfiguration {
                    colors: palette.backdrop_colors().to_vec(),
                    neutral: palette.is_neutral,
                    ..BackgroundConfiguration::default()
                },
                accent: palette,
                small: {
                    let (width, height) = tint_artwork::thumbnail_size(decoded.width, decoded.height, BACKDROP_PIXELS);
                    tint_artwork::resize(&decoded, width, height)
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

/// The Mac blurs the backdrop from the cover's 96-pixel thumbnail
/// (CoverAppearance), so the radius means the same on both.
const BACKDROP_PIXELS: u32 = 96;

/// The still backdrop: `small` blurred by `radius` pixels (Settings' Cover
/// backdrop, 0 to 18), its edges carried outwards as Core Image's
/// `clampedToExtent` does so they don't darken. Three box blurs stand in for
/// the Gaussian: for a 96-pixel picture stretched over a window the two can't
/// be told apart, and the whole takes well under a millisecond.
pub fn backdrop(small: &tint_artwork::Image, radius: f32) -> SharedPixelBuffer<Rgba8Pixel> {
    let (width, height) = (small.width as usize, small.height as usize);
    let mut pixels = small.pixels.clone();
    if width > 0 && height > 0 && radius >= 0.5 {
        let mut scratch = vec![0u8; pixels.len()];
        for box_radius in box_radii(radius) {
            box_blur(&pixels, &mut scratch, width, height, box_radius, (4, width * 4));
            box_blur(&scratch, &mut pixels, height, width, box_radius, (width * 4, 4));
        }
    }
    SharedPixelBuffer::clone_from_slice(&pixels, small.width, small.height)
}

/// The radii of three box blurs whose sum is a Gaussian of standard deviation
/// `sigma` (Kovesi's widths, halved).
fn box_radii(sigma: f32) -> [usize; 3] {
    let ideal = (12.0 * sigma * sigma / 3.0 + 1.0).sqrt();
    let lower = { let lower = ideal.floor() as i32; if lower % 2 == 0 { lower - 1 } else { lower } }.max(1);
    let upper = lower + 2;
    let m = ((12.0 * sigma * sigma - (3 * lower * lower + 12 * lower + 9) as f32) / (-4 * lower - 4) as f32).round() as i32;
    let width = |pass: i32| if pass < m { lower } else { upper };
    [0, 1, 2].map(|pass| ((width(pass) - 1) / 2) as usize)
}

/// One box blur along `lines` lines of `length` pixels each, reading from
/// `from` and writing to `to`. `(step, stride)`: bytes from one pixel to the
/// next along a line, and from one line to the next. Pixels past the ends are
/// the end pixels.
fn box_blur(from: &[u8], to: &mut [u8], length: usize, lines: usize, radius: usize, (step, stride): (usize, usize)) {
    let window = (2 * radius + 1) as u32;
    let last = length - 1;
    for line in 0..lines {
        let base = line * stride;
        let at = |index: usize, channel: usize| u32::from(from[base + index.min(last) * step + channel]);
        for channel in 0..4 {
            let mut sum: u32 = (0..=2 * radius).map(|offset| at(offset.saturating_sub(radius), channel)).sum();
            for index in 0..length {
                to[base + index * step + channel] = ((sum + window / 2) / window) as u8;
                sum += at(index + radius + 1, channel);
                sum -= at(index.saturating_sub(radius), channel);
            }
        }
    }
}

/// The room under the card for its reflection, as a share of the card's side:
/// cover.slint's Card leaves 0.21 of its width below a card 0.9 of it wide.
/// The Image there is this many sides tall.
const REFLECTION: f32 = 0.2333;
/// How bright the reflection is where it meets the card (FloatingCover's mirrorFade).
const REFLECTION_LIGHT: f32 = 0.32;
/// The card's corner radius, as a share of its side.
const CORNER: f32 = 0.085;

/// The card's reflection from `pixels` (premultiplied RGBA, rows top down):
/// the square the card shows (`image-fit: cover` takes the middle), its
/// bottom strip upside down, fading from 0.32 to nothing over the room under
/// the card, with the card's rounded corners at the top. Only the strip that
/// shows is kept: 600 x 140 pixels, a quarter of a whole flipped cover.
fn reflection(pixels: &[u8], width: u32, height: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    let side = width.min(height) as usize;
    let (left, top) = ((width as usize - side) / 2, (height as usize - side) / 2);
    let rows = ((side as f32 * REFLECTION).ceil() as usize).clamp(1, side.max(1));
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(side as u32, rows as u32);
    if side == 0 {
        return out;
    }
    let row_bytes = width as usize * 4;
    let radius = side as f32 * CORNER;
    let target = out.make_mut_bytes();
    for row in 0..rows {
        let source_row = top + side - 1 - row;
        let source = &pixels[source_row * row_bytes + left * 4..][..side * 4];
        let light = REFLECTION_LIGHT * (1.0 - (row as f32 + 0.5) / rows as f32);
        let to = &mut target[row * side * 4..][..side * 4];
        for (column, (to, from)) in to.chunks_exact_mut(4).zip(source.chunks_exact(4)).enumerate() {
            let scale = ((light * corner_coverage(column, row, side, radius)) * 256.0) as u16;
            for (to, from) in to.iter_mut().zip(from) {
                *to = ((u16::from(*from) * scale) >> 8) as u8;
            }
        }
    }
    out
}

/// How much of pixel (`column`, `row`) lies inside the card's mirrored bottom
/// corners, which round the strip's top corners: 1 inside, 0 outside, a
/// fraction along the curve so the edge is smooth.
fn corner_coverage(column: usize, row: usize, side: usize, radius: f32) -> f32 {
    let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
    if y >= radius {
        return 1.0;
    }
    let cx = if x < radius { radius } else if x > side as f32 - radius { side as f32 - radius } else { return 1.0 };
    let distance = ((x - cx).powi(2) + (y - radius).powi(2)).sqrt();
    (radius - distance + 0.5).clamp(0.0, 1.0)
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
        assert_eq!((cover.reflection.width(), cover.reflection.height()), (100, 24));

        assert_ne!(cover.palette.colors, BackgroundConfiguration::default().colors);
        assert!(artwork.accept(generation));
        assert!(!artwork.select(Some("fixture")));
        artwork.load(|_, _| panic!("already delivered"));
        assert!(!artwork.accept(generation));
    }

    #[test]
    fn the_reflection_is_the_strip_under_the_card_with_its_corners() {
        // An opaque cover, white above and red in its bottom fifth, 120 x 100:
        // the card shows its middle 100 x 100.
        let (width, height) = (120u32, 100u32);
        let mut pixels = Vec::new();
        for row in 0..height {
            for column in 0..width {
                let edge = column < 10 || column >= 110;
                pixels.extend_from_slice(if edge { &[0, 0, 255, 255] } else if row >= 80 { &[255, 0, 0, 255] } else { &[255, 255, 255, 255] });
            }
        }
        let strip = reflection(&pixels, width, height);
        assert_eq!((strip.width(), strip.height()), (100, 24));
        let at = |column: u32, row: u32| -> [u8; 4] {
            let index = ((row * strip.width() + column) * 4) as usize;
            strip.as_bytes()[index..index + 4].try_into().unwrap()
        };
        // Its top row is the card's bottom row, red, at 0.32 of its light; the
        // cropped blue sides never show.
        let middle = at(50, 0);
        assert!((78..=81).contains(&middle[3]) && middle[0] == middle[3] && middle[1] == 0 && middle[2] == 0, "{middle:?}");
        // It fades to nothing by its bottom row.
        assert!(at(50, 23)[3] <= 4, "{:?}", at(50, 23));
        // The corners are rounded: nothing at the very corner, all of the light
        // a radius in.
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(99, 0)[3], 0);
        assert_eq!(at(9, 0)[3], middle[3]);
        assert_eq!(at(1, 9)[3], at(50, 9)[3], "the curve ends where the side starts");
    }

    #[test]
    fn the_backdrop_blur_spreads_an_edge_and_keeps_flat_colour_flat() {
        // 96 x 64, black on the left half and white on the right.
        let (width, height) = (96u32, 64u32);
        let pixels = (0..width * height)
            .flat_map(|index| if index % width < width / 2 { [0, 0, 0, 255] } else { [255, 255, 255, 255] })
            .collect();
        let small = tint_artwork::Image { width, height, pixels };
        let at = |image: &SharedPixelBuffer<Rgba8Pixel>, x: u32| image.as_slice()[(10 * width + x) as usize];
        let sharp = backdrop(&small, 0.0);
        assert_eq!(sharp.as_bytes(), &small.pixels[..]);
        let soft = backdrop(&small, 8.0);
        // The far edges stay what they were: no darkening from outside.
        assert_eq!(at(&soft, 0).r, 0);
        assert_eq!(at(&soft, width - 1).r, 255);
        assert_eq!(at(&soft, width - 1).a, 255);
        // Across the middle the step has become a slope, about half way at it.
        assert!((100..156).contains(&at(&soft, width / 2).r), "{}", at(&soft, width / 2).r);
        assert!(at(&soft, width / 2 - 8).r > 5 && at(&soft, width / 2 + 8).r < 250);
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
