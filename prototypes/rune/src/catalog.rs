//! The study's made-up music: songs, artists, words and photos.

use rune::{ImageLimits, Pixels, image::raster_rgba_cover};
use std::sync::OnceLock;
use tint_artwork::{CoverPalette, Image, Rgb};
use tint_ui::model::Palette;

pub struct Song {
    pub title: &'static str,
    pub artist: &'static str,
    pub album: &'static str,
    pub seconds: usize,
    pub art: usize,
}

pub const SONGS: &[Song] = &[
    Song { title: "Slow Motion", artist: "Mira Vale", album: "Blue Hour", seconds: 252, art: 22 },
    Song { title: "Radio Silence", artist: "Northline", album: "Soft Signal", seconds: 214, art: 8 },
    Song { title: "Passenger Seat", artist: "Low Season", album: "Open Road", seconds: 198, art: 10 },
    Song { title: "Everything in Waves", artist: "Iris Bloom", album: "Coastline", seconds: 276, art: 19 },
    Song { title: "After the Rain", artist: "The Hours", album: "Overnight", seconds: 207, art: 20 },
    Song { title: "In Orbit", artist: "Neon Choir", album: "Satellite", seconds: 301, art: 1 },
    Song { title: "Dissolve", artist: "Juniper", album: "Field Notes", seconds: 205, art: 2 },
    Song { title: "Good Company", artist: "City Lights", album: "Live at the Forum", seconds: 258, art: 0 },
    Song { title: "Another Morning", artist: "Mira Vale", album: "Second Sun", seconds: 228, art: 12 },
    Song { title: "Breathe In", artist: "Northline", album: "Still Life", seconds: 189, art: 3 },
    Song { title: "Half Awake", artist: "Iris Bloom", album: "Daydreams", seconds: 231, art: 14 },
    Song { title: "Stay a Little Longer", artist: "Low Season", album: "Timberline", seconds: 224, art: 16 },
];

pub const PLAYLISTS: &[(&str, usize)] = &[
    ("Night Drive", 21),
    ("Golden Hour", 11),
    ("Deep Focus", 5),
    ("On Repeat", 13),
    ("Pacific Highway", 7),
    ("Sunday Morning", 4),
    ("After Hours", 18),
    ("Live Sessions", 24),
    ("Acoustic", 26),
    ("In the Studio", 17),
];

pub const ARTISTS: &[(&str, usize)] = &[
    ("Mira Vale", 29),
    ("Northline", 9),
    ("Low Season", 6),
    ("Iris Bloom", 25),
    ("The Hours", 23),
    ("Neon Choir", 28),
    ("Juniper", 15),
    ("City Lights", 27),
];

/// What Spotify would call each of the `ARTISTS`. It has no word for some, as the real one hasn't.
pub const GENRES: &[&[&str]] = &[
    &["dream pop", "indie pop"],
    &["melodic techno", "progressive house"],
    &["pop"],
    &["indie folk", "singer-songwriter"],
    &["slowcore", "sad lo-fi"],
    &[],
    &["ukrainian hip hop"],
    &["alternative rock", "rock"],
];

pub const LINES: &str = include_str!("../lyrics.txt");

/// Every photo decoded, with what its colours come to. Once for all windows: the tests open hundreds of them, and this
/// was 57 of the 59 ms that one takes.
pub fn artwork() -> &'static [(Pixels, Palette)] {
    static DECODED: OnceLock<Vec<(Pixels, Palette)>> = OnceLock::new();
    DECODED.get_or_init(|| {
        PHOTOS
            .iter()
            .map(|&(bytes, size)| {
                let rgba = raster_rgba_cover(bytes, size, ImageLimits::new()).unwrap();
                let colors = palette(&rgba, size as usize);
                (Pixels::from_rgba(size, size, rgba), colors)
            })
            .collect()
    })
}

/// The cover's colours as the app reads them from a real cover (`tint-artwork`,
/// the Mac's `CoverPalette` in Rust), so what is lit by them here is lit as it
/// is over an account: accent first, each bright enough to glow.
pub fn palette(rgba: &[u8], side: usize) -> Palette {
    let image = Image { width: side as u32, height: side as u32, pixels: rgba.to_vec() };
    let cover = CoverPalette::of(&image);
    let packed = |color: &Rgb| [color.r, color.g, color.b].iter().fold(0u32, |all, channel| (all << 8) | (channel.clamp(0.0, 1.0) * 255.0).round() as u32);
    Palette {
        colors: [0, 1, 2, 3].map(|index| packed(&cover.colors[index])),
        accent: packed(&cover.highlight),
        neutral: cover.is_neutral,
    }
}

const PHOTOS: &[(&[u8], u32)] = &[
    (include_bytes!("../assets/photo-1459749411175-04bf5292ceea.jpg"), 200),
    (include_bytes!("../assets/photo-1462331940025-496dfbfc7564.jpg"), 200),
    (include_bytes!("../assets/photo-1469474968028-56623f02e42e.jpg"), 200),
    (include_bytes!("../assets/photo-1470770841072-f978cf4d019e.jpg"), 200),
    (include_bytes!("../assets/photo-1470770903676-69b98201ea1c.jpg"), 200),
    (include_bytes!("../assets/photo-1473448912268-2022ce9509d8.jpg"), 200),
    (include_bytes!("../assets/photo-1493225457124-a3eb161ffa5f.jpg"), 256),
    (include_bytes!("../assets/photo-1493246507139-91e8fad9978e.jpg"), 200),
    (include_bytes!("../assets/photo-1495567720989-cebdbdd97913.jpg"), 200),
    (include_bytes!("../assets/photo-1498038432885-c6f3f1b912ee.jpg"), 256),
    (include_bytes!("../assets/photo-1500530855697-b586d89ba3ee.jpg"), 200),
    (include_bytes!("../assets/photo-1500534314209-a25ddb2bd429.jpg"), 200),
    (include_bytes!("../assets/photo-1500534623283-312aade485b7.jpg"), 200),
    (include_bytes!("../assets/photo-1506157786151-b8491531f063.jpg"), 200),
    (include_bytes!("../assets/photo-1507525428034-b723cf961d3e.jpg"), 200),
    (include_bytes!("../assets/photo-1470225620780-dba8ba36b745.jpg"), 256),
    (include_bytes!("../assets/photo-1511497584788-876760111969.jpg"), 200),
    (include_bytes!("../assets/photo-1511671782779-c97d3d27a1d4.jpg"), 200),
    (include_bytes!("../assets/photo-1516280440614-37939bbacd81.jpg"), 200),
    (include_bytes!("../assets/photo-1518837695005-2083093ee35b.jpg"), 200),
    (include_bytes!("../assets/photo-1519501025264-65ba15a82390.jpg"), 200),
    (include_bytes!("../assets/photo-1519608487953-e999c86e7455.jpg"), 432),
    (include_bytes!("../assets/photo-1519681393784-d120267933ba.jpg"), 600),
    (include_bytes!("../assets/photo-1510915361894-db8b60106cb1.jpg"), 256),
    (include_bytes!("../assets/photo-1524368535928-5b5e00ddc76b.jpg"), 200),
    (include_bytes!("../assets/photo-1524650359799-842906ca1c06.jpg"), 256),
    (include_bytes!("../assets/photo-1525201548942-d8732f6617a0.jpg"), 200),
    (include_bytes!("../assets/photo-1531058020387-3be344556be6.jpg"), 256),
    (include_bytes!("../assets/photo-1485579149621-3123dd979885.jpg"), 256),
    (include_bytes!("../assets/photo-1504898770365-14faca6a7320.jpg"), 256),
];
