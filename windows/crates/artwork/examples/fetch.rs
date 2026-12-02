//! Fetches one cover over HTTPS with the system's TLS and decodes it: the one
//! part of this crate the tests can't reach, since they use no network.
//!
//!   cargo run --release -p tint-artwork --example fetch -- <https URL> [pixels]
//!
//! On Windows this is the check that SChannel and the system's certificates work.

use std::time::Instant;
use tint_artwork::{ArtworkCache, CoverColorExtractor, DiskCache, Fetch, HttpFetcher, downsample};

fn main() {
    let mut arguments = std::env::args().skip(1);
    let url = arguments.next().expect("usage: fetch <https URL> [pixels]");
    let pixels: u32 = arguments.next().and_then(|p| p.parse().ok()).unwrap_or(96);

    let fetcher = HttpFetcher::new();
    let start = Instant::now();
    let bytes = match fetcher.fetch(&url) {
        Ok(bytes) => bytes,
        Err(error) => {
            println!("not fetched: {error}");
            std::process::exit(1);
        }
    };
    println!("fetched {} bytes in {:.0} ms", bytes.len(), start.elapsed().as_secs_f64() * 1000.0);
    let start = Instant::now();
    let again = fetcher.fetch(&url).map(|b| b.len());
    println!("again on the kept connection: {again:?} in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    match downsample(&bytes, pixels) {
        Ok(image) => {
            let colors = CoverColorExtractor::colors(&image).unwrap();
            println!("decoded at {}x{}; accent {:?}, neutral {}", image.width, image.height, colors.accent.to_f32(), colors.is_neutral);
        }
        Err(error) => println!("not a cover: {error}"),
    }

    // The same through the cache with files in front, twice: the second from disk.
    let folder = std::env::temp_dir().join(format!("tint-artwork-fetch-{}", std::process::id()));
    for _ in 0..2 {
        let cache = ArtworkCache::new(DiskCache::new(HttpFetcher::new(), &folder));
        let start = Instant::now();
        let image = cache.load(&url, pixels);
        println!("through the cache: {:?} in {:.1} ms", image.map(|i| (i.width, i.height)), start.elapsed().as_secs_f64() * 1000.0);
    }
    let _ = std::fs::remove_dir_all(&folder);
}
