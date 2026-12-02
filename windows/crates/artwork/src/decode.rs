//! Port of `ArtworkCache.downsample` in Sources/Floe/Images/Artwork.swift: a
//! cover's JPEG or PNG bytes to pixels at the size it is shown, never larger.
//!
//! The Mac asks ImageIO for a thumbnail. Here a JPEG is decoded at the smallest
//! of its own reduced sizes (an eighth, a quarter, a half) that still covers the
//! request, so a 640-pixel cover shown in a 96-pixel row never exists at 640,
//! and a PNG is averaged down row by row as it is read. What is left to do, at
//! most a halving, is one pass of a Catmull-Rom filter.
//!
//! Measured with `cargo run --release --example measure`, for a 640×640 JPEG
//! of 133 KB: shown at 300 pixels it takes 2.1 ms and holds 674 KB at the most
//! (the 351 KB result and the 307 KB half-size decode) where the whole cover is
//! 1.6 MB; at 96 pixels 1.7 ms, 36 KB kept and 0.5 to 1 MB while decoding;
//! whole, 2.6 ms. Reading the file's Huffman codes is over half of each and no
//! reduction skips it. Reading the colours of the 96-pixel thumbnail takes 61 µs.
//!
//! `jpeg-decoder` is used because it has that reduced decoding. Above 128 pixels
//! it decodes on three short-lived threads of its own, one per colour plane, and
//! what waits between them makes the peak vary: up to 1.3 MB was seen. `zune-jpeg`
//! (already in the app through Slint) decodes a whole 640-pixel cover in 1.3 ms
//! on one thread but, at 0.5.15, only whole: 1.2 MB every time, then a wide
//! filter down. Its next version has reduced decoding and is worth trying then.
//!
//! Not ported: ImageIO turns a picture by its EXIF orientation and converts
//! from the file's colour profile. Spotify's covers carry neither.

use std::fmt;
use std::io::Cursor;

/// More than any cover: a decode that would need more is refused, not attempted.
const LARGEST_DECODE: usize = 64 * 1024 * 1024;

/// Rows, small cards and the 96 pixels the colours are read from: up to this
/// size a JPEG is decoded at twice the size asked for (see `jpeg`).
const SMALL_THUMBNAIL: u32 = 128;

/// Pixels: 8 bits each of red, green, blue and alpha, alpha premultiplied, rows
/// top to bottom with nothing between them. A JPEG is opaque, so its pixels are
/// the same premultiplied or not.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Image {
    /// What the image costs to keep, which is what `ArtworkCache` budgets.
    pub fn bytes(&self) -> usize {
        self.pixels.len()
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

#[derive(Debug)]
pub enum DecodeError {
    /// Neither a JPEG nor a PNG.
    Unsupported,
    /// The file is damaged, or of a kind the decoder doesn't read.
    Malformed(String),
    /// No pixels, or more than `LARGEST_DECODE` would hold.
    Size,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Unsupported => write!(f, "neither a JPEG nor a PNG"),
            DecodeError::Malformed(why) => write!(f, "{why}"),
            DecodeError::Size => write!(f, "no pixels, or too many"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// How large ImageIO makes a thumbnail whose longer side may be `max_pixels`:
/// the shape is kept and a smaller image is never enlarged. For a cover that
/// isn't square ImageIO's shorter side can differ from this by a pixel.
pub fn thumbnail_size(width: u32, height: u32, max_pixels: u32) -> (u32, u32) {
    let (long, max) = (width.max(height) as u64, max_pixels.max(1) as u64);
    if long <= max {
        return (width, height);
    }
    let fit = |side: u32| ((side as u64 * max + long / 2) / long).max(1) as u32;
    (fit(width), fit(height))
}

/// The image in `data` with its longer side at most `max_pixels`
/// (`ArtworkCache.downsample(_:maxPixels:)`).
pub fn downsample(data: &[u8], max_pixels: u32) -> Result<Image, DecodeError> {
    let decoded = if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        jpeg(data, max_pixels)?
    } else if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        png(data, max_pixels)?
    } else {
        return Err(DecodeError::Unsupported);
    };
    Ok(resample(&decoded.borrow(), decoded.target.0, decoded.target.1, Filter::CatmullRom))
}

/// An image at another size, squeezed if the shape differs.
pub fn resize(image: &Image, width: u32, height: u32) -> Image {
    resample(&Pixels { width: image.width, height: image.height, channels: 4, data: &image.pixels }, width, height, Filter::CatmullRom)
}

/// Decoded pixels on their way to an `Image`: grey, RGB or premultiplied RGBA.
pub(crate) struct Pixels<'a> {
    pub width: u32,
    pub height: u32,
    /// 1, 3 or 4.
    pub channels: usize,
    pub data: &'a [u8],
}

struct Decoded {
    width: u32,
    height: u32,
    channels: usize,
    data: Vec<u8>,
    /// The size the caller asked for, which the pixels are at least as large as.
    target: (u32, u32),
}

impl Decoded {
    fn borrow(&self) -> Pixels<'_> {
        Pixels { width: self.width, height: self.height, channels: self.channels, data: &self.data }
    }
}

fn jpeg(data: &[u8], max_pixels: u32) -> Result<Decoded, DecodeError> {
    let malformed = |e: jpeg_decoder::Error| DecodeError::Malformed(format!("JPEG: {e}"));
    let mut decoder = jpeg_decoder::Decoder::new(data);
    decoder.set_max_decoding_buffer_size(LARGEST_DECODE);
    decoder.read_info().map_err(malformed)?;
    let info = decoder.info().ok_or(DecodeError::Size)?;
    if info.width == 0 || info.height == 0 {
        return Err(DecodeError::Size);
    }
    let target = thumbnail_size(info.width as u32, info.height as u32, max_pixels);
    // A JPEG usually stores colour at half the size of light and shade, and a
    // reduced decode reduces both, so a thumbnail decoded at just its own size
    // has its colour smeared over two pixels. Small ones are decoded at twice
    // their size instead: against ImageIO's 96-pixel thumbnail of the fixture
    // cover the mean difference falls from 2.4 to 1.2 of 255 (a whole decode
    // gives 1.0), for 0.2 ms and 230 KB more while decoding. Larger ones keep
    // the colour of a JPEG at their own size, as Spotify's own 300-pixel files do.
    let twice = if target.0.max(target.1) <= SMALL_THUMBNAIL { 2 } else { 1 };
    let cover = |side: u32| (side * twice).min(u16::MAX as u32) as u16;
    // The smallest of 1/8, 1/4, 1/2 and 1 that is at least that.
    let (width, height) = decoder.scale(cover(target.0), cover(target.1)).map_err(malformed)?;
    let decoded = decoder.decode().map_err(malformed)?;
    let (channels, data) = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => (1, decoded),
        jpeg_decoder::PixelFormat::RGB24 => (3, decoded),
        // Sixteen-bit greys arrive as pairs of bytes in the machine's order.
        jpeg_decoder::PixelFormat::L16 => (1, decoded.chunks_exact(2).map(|p| (u16::from_ne_bytes([p[0], p[1]]) >> 8) as u8).collect()),
        // Four inks, stored inverted as Photoshop writes them: paper white is 255.
        jpeg_decoder::PixelFormat::CMYK32 => {
            let ink = |c: u8, k: u8| ((c as u32 * k as u32 + 127) / 255) as u8;
            (3, decoded.chunks_exact(4).flat_map(|p| [ink(p[0], p[3]), ink(p[1], p[3]), ink(p[2], p[3])]).collect())
        }
    };
    if data.len() < width as usize * height as usize * channels {
        return Err(DecodeError::Malformed("JPEG: fewer pixels than its header says".into()));
    }
    Ok(Decoded { width: width as u32, height: height as u32, channels, data, target })
}

fn png(data: &[u8], max_pixels: u32) -> Result<Decoded, DecodeError> {
    let malformed = |e: png::DecodingError| DecodeError::Malformed(format!("PNG: {e}"));
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(data), png::Limits { bytes: LARGEST_DECODE });
    // Palettes, 1/2/4-bit greys, transparent colours and 16-bit samples all become
    // 8-bit grey, grey + alpha, RGB or RGBA.
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(malformed)?;
    let (width, height, interlaced) = (reader.info().width, reader.info().height, reader.info().interlaced);
    if width == 0 || height == 0 {
        return Err(DecodeError::Size);
    }
    let (samples, alpha) = match reader.output_color_type().0 {
        png::ColorType::Grayscale => (1, false),
        png::ColorType::GrayscaleAlpha => (2, true),
        png::ColorType::Rgb => (3, false),
        png::ColorType::Rgba => (4, true),
        png::ColorType::Indexed => return Err(DecodeError::Malformed("PNG: its palette was not applied".into())),
    };
    let target = thumbnail_size(width, height, max_pixels);
    // Every `step` x `step` block of the file becomes one pixel, the largest
    // whole number that leaves at least the target. A 1024-pixel cover for a
    // 96-pixel row is then never held larger than 103 pixels: 42 KB, not 4 MB.
    let step = (width / target.0).min(height / target.1).max(1);
    let (reduced_width, reduced_height) = (width.div_ceil(step), height.div_ceil(step));
    let channels = if alpha { 4 } else { samples };
    if reduced_width as usize * reduced_height as usize * channels > LARGEST_DECODE {
        return Err(DecodeError::Size);
    }
    let mut reducer = Reducer::new(width, step, samples, alpha, reduced_width as usize * reduced_height as usize * channels);
    if interlaced {
        // An interlaced file's rows arrive out of order, so it is read whole.
        let mut whole = vec![0; reader.output_buffer_size().ok_or(DecodeError::Size)?];
        let frame = reader.next_frame(&mut whole).map_err(malformed)?;
        for row in whole.chunks_exact(frame.line_size).take(height as usize) {
            reducer.push(row);
        }
    } else {
        while let Some(row) = reader.next_row().map_err(malformed)? {
            reducer.push(row.data());
        }
    }
    let data = reducer.finish();
    if data.len() != reduced_width as usize * reduced_height as usize * channels {
        return Err(DecodeError::Malformed("PNG: fewer rows than its header says".into()));
    }
    Ok(Decoded { width: reduced_width, height: reduced_height, channels, data, target })
}

/// Averages a PNG's rows down by a whole number as they are read, and
/// premultiplies its alpha, so the whole file's pixels never exist at once.
struct Reducer {
    width: usize,
    step: usize,
    /// Samples a pixel has in the file: 1 to 4.
    samples: usize,
    alpha: bool,
    /// Sums for the output row being gathered: its channels, then how many pixels.
    sums: Vec<u32>,
    rows: usize,
    out: Vec<u8>,
}

impl Reducer {
    fn new(width: u32, step: u32, samples: usize, alpha: bool, capacity: usize) -> Reducer {
        let reduced = width.div_ceil(step) as usize;
        Reducer { width: width as usize, step: step as usize, samples, alpha, sums: vec![0; reduced * 5], rows: 0, out: Vec::with_capacity(capacity) }
    }

    fn push(&mut self, row: &[u8]) {
        for (x, p) in row.chunks_exact(self.samples).take(self.width).enumerate() {
            let sum = &mut self.sums[x / self.step * 5..][..5];
            match (self.samples, self.alpha) {
                (1, _) => sum[0] += p[0] as u32,
                (3, _) => (0..3).for_each(|i| sum[i] += p[i] as u32),
                // Colour is weighed by its alpha: a transparent pixel has none to give.
                (2, _) => {
                    (0..3).for_each(|i| sum[i] += p[0] as u32 * p[1] as u32);
                    sum[3] += p[1] as u32;
                }
                _ => {
                    (0..3).for_each(|i| sum[i] += p[i] as u32 * p[3] as u32);
                    sum[3] += p[3] as u32;
                }
            }
            sum[4] += 1;
        }
        self.rows += 1;
        if self.rows == self.step {
            self.flush();
        }
    }

    fn flush(&mut self) {
        for sum in self.sums.chunks_exact_mut(5) {
            let count = sum[4].max(1);
            let mean = |total: u32, by: u32| ((total + by / 2) / by) as u8;
            if self.alpha {
                self.out.extend([mean(sum[0], count * 255), mean(sum[1], count * 255), mean(sum[2], count * 255), mean(sum[3], count)]);
            } else {
                self.out.extend(sum[..self.samples].iter().map(|s| mean(*s, count)));
            }
            sum.fill(0);
        }
        self.rows = 0;
    }

    fn finish(mut self) -> Vec<u8> {
        if self.rows > 0 {
            self.flush();
        }
        self.out
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Filter {
    /// Every source pixel under an output pixel, by the area of it that is.
    Box,
    /// Sharp without ringing: the cubic that passes through its samples.
    CatmullRom,
}

impl Filter {
    fn radius(self) -> f32 {
        match self {
            Filter::Box => 0.5,
            Filter::CatmullRom => 2.0,
        }
    }

    /// The weight of a source pixel whose centre is `x` output pixels away
    /// (source pixels, when enlarging) and which is `width` of them wide.
    fn weight(self, x: f32, width: f32) -> f32 {
        match self {
            Filter::Box => ((x + width / 2.0).min(0.5) - (x - width / 2.0).max(-0.5)).max(0.0),
            Filter::CatmullRom => {
                let x = x.abs();
                if x < 1.0 {
                    (1.5 * x - 2.5) * x * x + 1.0
                } else if x < 2.0 {
                    ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// For each output pixel along one axis: the first source pixel it reads and
/// that many weights, which sum to one.
struct Taps {
    starts: Vec<usize>,
    count: usize,
    weights: Vec<f32>,
}

fn taps(source: usize, output: usize, filter: Filter) -> Taps {
    let scale = source as f32 / output as f32;
    // Shrinking widens the filter so that every source pixel is counted.
    let stretch = scale.max(1.0);
    let radius = filter.radius() * stretch;
    let count = ((radius * 2.0).ceil() as usize + 1).min(source);
    let mut taps = Taps { starts: Vec::with_capacity(output), count, weights: Vec::with_capacity(output * count) };
    for i in 0..output {
        let centre = (i as f32 + 0.5) * scale;
        let first = ((centre - radius).floor().max(0.0) as usize).min(source - count);
        let begin = taps.weights.len();
        let mut total = 0.0;
        for j in first..first + count {
            let w = filter.weight((j as f32 + 0.5 - centre) / stretch, 1.0 / stretch);
            taps.weights.push(w);
            total += w;
        }
        // A filter can miss every pixel only when rounding leaves it between two.
        if total.abs() < 1e-6 {
            let nearest = (centre as usize).min(source - 1) - first;
            taps.weights[begin..].fill(0.0);
            taps.weights[begin + nearest] = 1.0;
            total = 1.0;
        }
        taps.weights[begin..].iter_mut().for_each(|w| *w /= total);
        taps.starts.push(first);
    }
    taps
}

/// The picture at `width` x `height`, as RGBA. Rows are blended first, one output
/// row at a time into a single row of floats, then filtered across: nothing the
/// size of the picture is held besides the source and the result.
pub(crate) fn resample(source: &Pixels, width: u32, height: u32, filter: Filter) -> Image {
    let (width, height) = (width.max(1), height.max(1));
    let mut pixels = vec![255u8; width as usize * height as usize * 4];
    if source.width == 0 || source.height == 0 {
        pixels.fill(0);
    } else if (source.width, source.height) == (width, height) {
        // Nothing to filter: the bytes are only laid out as RGBA.
        match source.channels {
            1 => pixels.chunks_exact_mut(4).zip(source.data).for_each(|(p, v)| p[..3].fill(*v)),
            3 => pixels.chunks_exact_mut(4).zip(source.data.chunks_exact(3)).for_each(|(p, v)| p[..3].copy_from_slice(v)),
            _ => pixels.copy_from_slice(&source.data[..width as usize * height as usize * 4]),
        }
    } else {
        match source.channels {
            1 => filtered::<1>(source, width as usize, height as usize, filter, &mut pixels),
            3 => filtered::<3>(source, width as usize, height as usize, filter, &mut pixels),
            _ => filtered::<4>(source, width as usize, height as usize, filter, &mut pixels),
        }
    }
    Image { width, height, pixels }
}

/// Compiled once for each number of channels, so the sums over them are unrolled:
/// 640 to 600 pixels took 2.8 ms with the count read at run time and 2.1 ms so
/// (320 to 300, the common case, takes 0.5 ms).
fn filtered<const C: usize>(source: &Pixels, width: usize, height: usize, filter: Filter, pixels: &mut [u8]) {
    let (across, down) = (taps(source.width as usize, width, filter), taps(source.height as usize, height, filter));
    let stride = source.width as usize * C;
    let mut row = vec![0f32; stride];
    // `as u8` stops at 0 and 255, which is where an overshooting filter belongs.
    let byte = |v: f32| (v + 0.5) as u8;
    for (y, out) in pixels.chunks_exact_mut(width * 4).enumerate() {
        row.fill(0.0);
        for (j, weight) in down.weights[y * down.count..][..down.count].iter().enumerate() {
            let from = &source.data[(down.starts[y] + j) * stride..][..stride];
            for (sum, v) in row.iter_mut().zip(from) {
                *sum += *weight * *v as f32;
            }
        }
        for (x, p) in out.chunks_exact_mut(4).enumerate() {
            let weights = &across.weights[x * across.count..][..across.count];
            let from = &row[across.starts[x] * C..][..across.count * C];
            let mut sum = [0f32; C];
            for (weight, v) in weights.iter().zip(from.chunks_exact(C)) {
                for c in 0..C {
                    sum[c] += *weight * v[c];
                }
            }
            match C {
                1 => p[..3].fill(byte(sum[0])),
                3 => p[..3].copy_from_slice(&[byte(sum[0]), byte(sum[1]), byte(sum[2])]),
                _ => {
                    // Premultiplied colour can't be more than its alpha.
                    let alpha = byte(sum[3]);
                    p.copy_from_slice(&[byte(sum[0]).min(alpha), byte(sum[1]).min(alpha), byte(sum[2]).min(alpha), alpha]);
                }
            }
        }
    }
}
