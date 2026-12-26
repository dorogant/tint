//! Cover art for Tint on Windows: the port of Sources/Floe/Images.
//!
//! - `cache`: `ArtworkCache`, which fetches a cover once, decodes it at the size
//!   it is shown and keeps what is decoded within a budget;
//! - `fetch`: where its bytes come from, over HTTPS and from a folder of files;
//! - `decode`: JPEG or PNG bytes to pixels at a requested size;
//! - `palette`: the colours taken from a cover, for the accent and the live
//!   background, the same as the Mac's from the same pixels.
//!
//! There is no interface toolkit here: images are plain RGBA bytes and colours
//! are numbers. `tint-backdrop` takes `CoverPalette::backdrop_colors` and
//! `CoverPalette::is_neutral` as its `BackgroundConfiguration.colors` and `neutral`.
//!
//! One song's cover, as `CoverAppearance` on the Mac takes it:
//!
//! ```no_run
//! use tint_artwork::{ArtworkCache, CoverPalette, DiskCache, HttpFetcher};
//!
//! let covers = ArtworkCache::new(DiskCache::new(HttpFetcher::new(), "covers"));
//! let url = "https://example.invalid/cover.jpg";
//! // The cover itself, and the small copy its colours are read from.
//! let large = covers.image(url, 720, |cover| { /* hand it to the interface's thread */ });
//! let small = covers.image(url, 96, |thumbnail| {
//!     let palette = thumbnail.map(|t| CoverPalette::of(&t)).unwrap_or_default();
//!     let _ = (palette.rgb, palette.backdrop_colors(), palette.is_neutral);
//! });
//! // Dropping either says the song has changed and the image is no longer wanted.
//! drop((large, small));
//! ```

pub mod cache;
pub mod decode;
pub mod fetch;
pub mod palette;

pub use cache::{ArtworkCache, Fetch, FetchError, Limits, Request, Usage};
pub use decode::{DecodeError, Image, downsample, resize, thumbnail_size};
pub use fetch::{DiskCache, HttpFetcher};
pub use palette::{Colors, CoverColorExtractor, CoverPalette, OkLab, Rgb};
