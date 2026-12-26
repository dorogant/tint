//! Drawn covers for the tests. No real album art: every picture here is made by
//! the code below, from whole numbers and a fixed random sequence, so the same
//! bytes come out on any machine and the Swift harness's answers for them
//! (tests/fixtures/palette.json, which records a hash of each) stay comparable.
#![allow(dead_code)]

use serde_json::Value;
use tint_artwork::decode::Image;
use tint_artwork::palette::Rgb;

pub struct Cover {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// RGBA, premultiplied, rows top to bottom.
    pub pixels: Vec<u8>,
}

type Colour = [u8; 3];

/// The generator of `Tests/PaletteTests.swift`'s photo covers.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }

    fn below(&mut self, n: u32) -> u32 {
        (self.next() * n as f64) as u32
    }
}

struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Canvas {
    fn new(width: u32, height: u32, colour: Colour) -> Canvas {
        let mut canvas = Canvas { width, height, pixels: vec![255; (width * height * 4) as usize] };
        canvas.rect(0, 0, 1000, 1000, colour);
        canvas
    }

    fn set(&mut self, x: u32, y: u32, colour: Colour) {
        let p = ((y * self.width + x) * 4) as usize;
        self.pixels[p..p + 3].copy_from_slice(&colour);
    }

    /// A rectangle in thousandths of the canvas, so one drawing serves every size.
    fn rect(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, colour: Colour) {
        for y in y0 * self.height / 1000..y1 * self.height / 1000 {
            for x in x0 * self.width / 1000..x1 * self.width / 1000 {
                self.set(x, y, colour);
            }
        }
    }

    /// A hard-edged disc, centre and radius in thousandths of the width.
    fn disc(&mut self, cx: i64, cy: i64, radius: i64, colour: Colour) {
        let (w, h) = (self.width as i64, self.height as i64);
        for y in 0..h {
            for x in 0..w {
                // Pixel centres, in two-thousandths, so nothing is rounded.
                let dx = (2 * x + 1) * 1000 - 2 * cx * w;
                let dy = (2 * y + 1) * 1000 - 2 * cy * w;
                if dx * dx + dy * dy <= 4 * radius * radius * w * w {
                    self.set(x as u32, y as u32, colour);
                }
            }
        }
    }

    fn gradient(&mut self, from: Colour, to: Colour, vertical: bool) {
        let steps = if vertical { self.height } else { self.width } - 1;
        for y in 0..self.height {
            for x in 0..self.width {
                let t = if vertical { y } else { x };
                let mix = |a: u8, b: u8| ((a as u32 * (steps - t) + b as u32 * t + steps / 2) / steps.max(1)) as u8;
                self.set(x, y, [mix(from[0], to[0]), mix(from[1], to[1]), mix(from[2], to[2])]);
            }
        }
    }

    /// `Synthetic.photo`: a soft field of greys, each tinted by `cast`.
    fn photo(&mut self, cast: [f64; 3], seed: u64) {
        let mut random = Random(seed);
        let grey = |v: f64| -> Colour { [byte(v + cast[0] * v * 2.0), byte(v + cast[1] * v * 2.0), byte(v + cast[2] * v * 2.0)] };
        self.rect(0, 0, 1000, 1000, grey(0.22));
        for _ in 0..40 {
            let radius = 80.0 + random.next() * 300.0;
            let colour = grey(0.1 + random.next() * 0.75);
            let (x, y) = (random.next() * 1000.0, random.next() * 1000.0);
            self.disc(x as i64, y as i64, (radius / 2.0) as i64, colour);
        }
    }

    fn finish(self, name: &str) -> Cover {
        Cover { name: name.to_string(), width: self.width, height: self.height, pixels: self.pixels }
    }
}

/// A fully saturated colour from a hue in sixths of a turn times 256, in whole numbers.
fn hue(h: u32) -> Colour {
    let (sector, f) = ((h / 256) % 6, (h % 256) as u8);
    match sector {
        0 => [255, f, 0],
        1 => [255 - f, 255, 0],
        2 => [0, 255, f],
        3 => [0, 255 - f, 255],
        4 => [f, 0, 255],
        _ => [255, 0, 255 - f],
    }
}

fn flat(name: &str, colour: Colour) -> Cover {
    Canvas::new(96, 96, colour).finish(name)
}

fn vivid(name: &str, width: u32, height: u32) -> Cover {
    let mut c = Canvas::new(width, height, [250, 115, 31]);
    c.rect(0, 600, 1000, 1000, [26, 89, 242]);
    c.disc(500, 500, 250, [242, 38, 140]);
    c.disc(770, 230, 150, [250, 224, 26]);
    c.finish(name)
}

fn photo(name: &str, side: u32, cast: [f64; 3], seed: u64) -> Cover {
    let mut c = Canvas::new(side, side, [0, 0, 0]);
    c.photo(cast, seed);
    c.finish(name)
}

fn noise(name: &str, side: u32, seed: u64, pixel: impl Fn(&mut Random) -> Colour) -> Cover {
    let mut c = Canvas::new(side, side, [0, 0, 0]);
    let mut random = Random(seed);
    for y in 0..side {
        for x in 0..side {
            let colour = pixel(&mut random);
            c.set(x, y, colour);
        }
    }
    c.finish(name)
}

/// A colourful, photo-like field with a little grain: what a JPEG cover is like.
fn blobs(name: &str, side: u32, seed: u64) -> Cover {
    let mut c = Canvas::new(side, side, [0, 0, 0]);
    c.gradient([36, 52, 110], [214, 120, 64], true);
    let mut random = Random(seed);
    for _ in 0..48 {
        let radius = 40 + random.below(160) as i64;
        let base = hue(random.below(6 * 256));
        let shade = 90 + random.below(166);
        let colour = [0, 1, 2].map(|i| ((base[i] as u32 * shade + 60 * (255 - shade)) / 255) as u8);
        c.disc(random.below(1000) as i64, random.below(1000) as i64, radius, colour);
    }
    for p in c.pixels.chunks_exact_mut(4) {
        let grain = random.below(13) as i32 - 6;
        for v in &mut p[..3] {
            *v = (*v as i32 + grain).clamp(0, 255) as u8;
        }
    }
    c.finish(name)
}

pub fn covers() -> Vec<Cover> {
    let mut all = vec![
        flat("flat-red", [230, 25, 25]),
        flat("flat-navy", [10, 20, 70]),
        flat("flat-green", [40, 200, 90]),
        flat("flat-yellow", [250, 225, 25]),
        flat("flat-pastel", [250, 214, 224]),
        flat("flat-white", [255, 255, 255]),
        flat("flat-black", [0, 0, 0]),
        flat("flat-grey", [128, 128, 128]),
    ];

    for (name, from, to, vertical) in [
        ("gradient-sunset", [250, 115, 30], [120, 30, 160], false),
        ("gradient-navy", [20, 31, 92], [3, 5, 18], true),
        ("gradient-forest", [15, 56, 31], [3, 8, 5], true),
        ("gradient-grey", [0, 0, 0], [255, 255, 255], true),
    ] {
        let mut c = Canvas::new(96, 96, [0, 0, 0]);
        c.gradient(from, to, vertical);
        all.push(c.finish(name));
    }
    let mut rainbow = Canvas::new(96, 96, [0, 0, 0]);
    for y in 0..96 {
        for x in 0..96 {
            rainbow.set(x, y, hue(x * 16));
        }
    }
    all.push(rainbow.finish("gradient-rainbow"));

    // Greyscale covers, with and without a faint cast.
    all.push(photo("grey-photo", 96, [0.0, 0.0, 0.0], 1));
    all.push(photo("grey-photo-cool", 96, [-0.01, -0.012, 0.02], 3));
    all.push(photo("grey-photo-warm", 96, [0.025, 0.012, -0.015], 7));
    // One consistent tint and no other colour.
    all.push(photo("sepia", 96, [0.09, 0.03, -0.07], 11));
    all.push(photo("faint-sepia", 96, [0.065, 0.016, -0.055], 5));
    all.push(photo("violet-haze", 96, [0.025, -0.03, 0.06], 9));

    // Mostly black with one accent.
    let mut c = Canvas::new(96, 96, [8, 5, 5]);
    c.disc(510, 470, 130, [107, 8, 13]);
    c.rect(100, 830, 420, 900, [230, 230, 230]);
    all.push(c.finish("black-red-disc"));
    let mut c = Canvas::new(96, 96, [5, 5, 5]);
    c.rect(440, 400, 600, 560, [128, 10, 15]);
    all.push(c.finish("black-red-tiny"));
    let mut c = Canvas::new(96, 96, [5, 5, 5]);
    c.disc(520, 480, 100, [64, 255, 89]);
    c.rect(80, 840, 330, 920, [235, 235, 235]);
    all.push(c.finish("black-neon-mark"));
    let mut c = Canvas::new(96, 96, [5, 5, 5]);
    c.disc(885, 115, 25, [64, 255, 89]);
    c.rect(80, 840, 330, 920, [235, 235, 235]);
    all.push(c.finish("black-neon-speck"));
    let mut c = Canvas::new(96, 96, [5, 5, 5]);
    c.rect(0, 650, 1000, 1000, [84, 51, 28]);
    all.push(c.finish("black-brown"));
    let mut c = Canvas::new(96, 96, [5, 8, 20]);
    c.rect(0, 0, 1000, 750, [13, 26, 89]);
    all.push(c.finish("navy-bands"));

    // Type on a plain ground, as bars.
    let mut c = Canvas::new(96, 96, [5, 5, 5]);
    c.rect(140, 410, 800, 540, [245, 245, 245]);
    c.rect(140, 570, 620, 620, [179, 179, 179]);
    all.push(c.finish("black-white-bars"));
    let mut c = Canvas::new(96, 96, [242, 242, 240]);
    c.rect(120, 760, 700, 880, [13, 13, 13]);
    all.push(c.finish("white-black-bars"));

    let mut c = Canvas::new(96, 96, [250, 214, 224]);
    c.disc(750, 350, 350, [199, 222, 252]);
    c.disc(150, 850, 250, [252, 240, 204]);
    all.push(c.finish("pastel-fields"));

    // Noise: every pixel its own colour, vivid tiles, pale grain, near-black grain.
    all.push(noise("noise-rgb", 96, 21, |r| [r.below(256) as u8, r.below(256) as u8, r.below(256) as u8]));
    all.push(noise("noise-pastel", 96, 22, |r| [200 + r.below(56) as u8, 200 + r.below(56) as u8, 200 + r.below(56) as u8]));
    all.push(noise("noise-dark", 96, 23, |r| [r.below(40) as u8, r.below(40) as u8, r.below(40) as u8]));
    let mut tiles = Canvas::new(96, 96, [0, 0, 0]);
    let mut random = Random(24);
    for ty in 0..8 {
        for tx in 0..8 {
            let colour = hue(random.below(6 * 256));
            tiles.rect(tx * 125, ty * 125, (tx + 1) * 125, (ty + 1) * 125, colour);
        }
    }
    all.push(tiles.finish("noise-tiles"));

    // The same drawing at the sizes that reach the extractor in different ways:
    // 32 is read as it is, 96 is the app's thumbnail, 100 and 120x80 don't divide evenly.
    all.push(vivid("vivid", 96, 96));
    all.push(vivid("vivid-32", 32, 32));
    all.push(vivid("vivid-192", 192, 192));
    all.push(vivid("vivid-100", 100, 100));
    all.push(vivid("vivid-120x80", 120, 80));
    all.push(noise("noise-rgb-32", 32, 25, |r| [r.below(256) as u8, r.below(256) as u8, r.below(256) as u8]));
    all.push(photo("grey-photo-192", 192, [0.0, 0.0, 0.0], 13));
    all.push(blobs("blobs-640", 640, 31));

    // Half-transparent: colour fading out to the right, stored premultiplied.
    let mut fade = vivid("alpha-fade", 96, 96);
    for (i, p) in fade.pixels.chunks_exact_mut(4).enumerate() {
        let alpha = 255 - (i as u32 % 96) * 255 / 95;
        for v in &mut p[..3] {
            *v = ((*v as u32 * alpha + 127) / 255) as u8;
        }
        p[3] = alpha as u8;
    }
    all.push(fade);
    all
}

pub fn cover(name: &str) -> Cover {
    covers().into_iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no cover named {name}"))
}

/// FNV-1a, 64 bits: says a fixture was computed from these very bytes.
pub fn fnv(bytes: &[u8]) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for b in bytes {
        hash = (hash ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// What the Mac gave (tests/fixtures/palette.json).
pub fn fixture() -> Value {
    serde_json::from_str(&std::fs::read_to_string(fixtures().join("palette.json")).unwrap()).unwrap()
}

pub fn rgb(value: &Value) -> Rgb {
    let c: Vec<f64> = value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    Rgb::new(c[0], c[1], c[2])
}

pub fn gap(a: Rgb, b: Rgb) -> f64 {
    (a.r - b.r).abs().max((a.g - b.g).abs()).max((a.b - b.b).abs())
}

/// The largest and the mean difference between two pictures' colour bytes.
pub fn pixel_difference(a: &Image, b: &Image) -> (u8, f64) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let (mut worst, mut total) = (0, 0u64);
    for (x, y) in a.pixels.iter().zip(&b.pixels) {
        worst = worst.max(x.abs_diff(*y));
        total += x.abs_diff(*y) as u64;
    }
    (worst, total as f64 / a.pixels.len() as f64)
}
