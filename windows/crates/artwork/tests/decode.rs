//! Covers decoded at the size they are shown, against what ImageIO made of the
//! same files on the Mac (tests/fixtures/palette.json, "decoded" and
//! "thumbnailSizes"). The files in tests/fixtures/encoded were written by ImageIO
//! from the drawn covers of tests/common; none is a real cover.

mod common;

use serde_json::Value;
use tint_artwork::decode::{DecodeError, Image, downsample, resize, thumbnail_size};
use tint_artwork::palette::{CoverColorExtractor, Rgb};

fn fixture() -> Value {
    serde_json::from_str(&std::fs::read_to_string(common::fixtures().join("palette.json")).unwrap()).unwrap()
}

fn encoded(name: &str) -> Vec<u8> {
    std::fs::read(common::fixtures().join("encoded").join(name)).unwrap()
}

fn rgb(value: &Value) -> Rgb {
    let c: Vec<f64> = value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    Rgb::new(c[0], c[1], c[2])
}

fn gap(a: Rgb, b: Rgb) -> f64 {
    (a.r - b.r).abs().max((a.g - b.g).abs()).max((a.b - b.b).abs())
}

/// The largest and the mean difference between two pictures' colour bytes.
fn pixel_difference(a: &Image, b: &Image) -> (u8, f64) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let (mut worst, mut total) = (0, 0u64);
    for (x, y) in a.pixels.iter().zip(&b.pixels) {
        worst = worst.max(x.abs_diff(*y));
        total += x.abs_diff(*y) as u64;
    }
    (worst, total as f64 / a.pixels.len() as f64)
}

fn png(width: u32, height: u32, colour: png::ColorType, depth: png::BitDepth, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(colour);
    encoder.set_depth(depth);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    bytes
}

/// A thumbnail is as large as ImageIO's: the longer side is the request, the
/// shape is kept, and a small image is never enlarged. For shapes that aren't
/// square ImageIO's shorter side is sometimes a pixel off the rounded one.
#[test]
fn thumbnails_are_the_size_imageio_makes_them() {
    let json = fixture();
    for size in json["thumbnailSizes"].as_array().unwrap() {
        let n = |key: &str| size[key].as_u64().unwrap() as u32;
        let (width, height, max) = (n("width"), n("height"), n("maxPixels"));
        let mine = thumbnail_size(width, height, max);
        let theirs = (n("thumbnailWidth"), n("thumbnailHeight"));
        assert_eq!(mine.0.max(mine.1), theirs.0.max(theirs.1), "{width}x{height} at {max}");
        assert!(mine.0.abs_diff(theirs.0) <= 1 && mine.1.abs_diff(theirs.1) <= 1, "{width}x{height} at {max}: {mine:?}, ImageIO {theirs:?}");
        if width == height {
            assert_eq!(mine, theirs);
        }
    }
    assert_eq!(thumbnail_size(640, 640, 300), (300, 300));
    assert_eq!(thumbnail_size(64, 64, 96), (64, 64));
    assert_eq!(thumbnail_size(1, 5000, 10), (1, 10));
}

/// Tests/ArtworkTests.swift's cover: a flat 1024-pixel PNG, at the three sizes
/// the app asks for at once.
#[test]
fn a_png_decodes_at_each_size_asked_for() {
    let flat: Vec<u8> = [51u8, 179, 102].repeat(1024 * 1024);
    let bytes = png(1024, 1024, png::ColorType::Rgb, png::BitDepth::Eight, &flat);
    for pixels in [96, 512, 720, 1024, 4000] {
        let image = downsample(&bytes, pixels).unwrap();
        let side = pixels.min(1024);
        assert_eq!((image.width, image.height), (side, side));
        assert_eq!(image.bytes(), (side * side * 4) as usize);
        assert!(image.pixels.chunks_exact(4).all(|p| p == [51, 179, 102, 255]), "a flat cover stays flat at {pixels}");
    }
}

/// Every kind of PNG gives the same picture: grey, palette, 16-bit, interlaced,
/// with and without alpha. Transparent pixels come out premultiplied.
#[test]
fn every_kind_of_png_is_read() {
    let cover = common::cover("vivid-100");
    let whole = Image { width: 100, height: 100, pixels: cover.pixels.clone() };
    let rgb: Vec<u8> = cover.pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let deep: Vec<u8> = rgb.iter().flat_map(|v| [*v, *v]).collect();
    for (name, bytes) in [
        ("RGB", png(100, 100, png::ColorType::Rgb, png::BitDepth::Eight, &rgb)),
        ("RGBA", png(100, 100, png::ColorType::Rgba, png::BitDepth::Eight, &cover.pixels)),
        ("ImageIO's, interlaced", encoded("vivid-100-interlaced.png")),
        ("16-bit", png(100, 100, png::ColorType::Rgb, png::BitDepth::Sixteen, &deep)),
        ("ImageIO's", encoded("vivid-100.png")),
    ] {
        assert_eq!(downsample(&bytes, 100).unwrap(), whole, "{name}");
        // Averaged down as it is read (by 2, then filtered to 40) or read whole
        // first (interlaced): the same picture either way.
        let small = downsample(&bytes, 40).unwrap();
        assert_eq!((small.width, small.height), (40, 40), "{name}");
        let (worst, mean) = pixel_difference(&small, &downsample(&png(100, 100, png::ColorType::Rgb, png::BitDepth::Eight, &rgb), 40).unwrap());
        assert!(worst == 0 && mean == 0.0, "{name}: {worst} {mean}");
        let (_, mean) = pixel_difference(&small, &resize(&whole, 40, 40));
        assert!(mean < 2.0, "{name}: a reduced read must look like the whole picture made smaller ({mean})");
    }

    let grey: Vec<u8> = (0..64u32 * 64).map(|i| (i % 64 * 4) as u8).collect();
    let image = downsample(&png(64, 64, png::ColorType::Grayscale, png::BitDepth::Eight, &grey), 64).unwrap();
    assert!(image.pixels.chunks_exact(4).zip(&grey).all(|(p, v)| p == [*v, *v, *v, 255]));

    // Straight alpha in the file, premultiplied out: half-transparent white is mid grey.
    let image = downsample(&png(2, 1, png::ColorType::Rgba, png::BitDepth::Eight, &[255, 255, 255, 128, 200, 100, 0, 0]), 2).unwrap();
    assert_eq!(image.pixels, [128, 128, 128, 128, 0, 0, 0, 0]);
    let image = downsample(&png(2, 1, png::ColorType::GrayscaleAlpha, png::BitDepth::Eight, &[255, 128, 200, 255]), 2).unwrap();
    assert_eq!(image.pixels, [128, 128, 128, 128, 200, 200, 200, 255]);

    // ImageIO wrote this one from premultiplied pixels and gives them back as they were, within a step.
    let fade = common::cover("alpha-fade");
    let image = downsample(&encoded("alpha-fade.png"), 96).unwrap();
    let (worst, _) = pixel_difference(&image, &Image { width: 96, height: 96, pixels: fade.pixels });
    assert!(worst <= 2, "premultiplied, to straight in the file, and back: {worst}");
}

/// The three JPEGs: baseline, progressive and one-channel grey. Decoding at a
/// reduced size gives the picture a whole decode made smaller would, less the
/// colour detail a reduced decode loses: thumbnails up to 128 pixels are decoded
/// at twice their size and keep it, larger ones have colour at half their size.
/// The covers are drawn with hard edges between saturated colours, which is as
/// far apart as the two can be.
#[test]
fn jpegs_decode_at_a_reduced_size() {
    for (file, name, side) in [("blobs-640.jpg", "blobs-640", 640u32), ("vivid-192-progressive.jpg", "vivid-192", 192), ("grey-photo-192-grey.jpg", "grey-photo-192", 192)] {
        let bytes = encoded(file);
        let whole = downsample(&bytes, side).unwrap();
        assert_eq!((whole.width, whole.height), (side, side), "{file}");
        assert!(whole.pixels.chunks_exact(4).all(|p| p[3] == 255), "{file}: a JPEG is opaque");
        // What was drawn, within what the JPEG's quality loses.
        let drawn = common::cover(name);
        let (_, mean) = pixel_difference(&whole, &Image { width: side, height: side, pixels: drawn.pixels });
        assert!(mean < 4.0, "{file}: {mean} from the cover it was encoded from");
        for pixels in [32, 64, 96, 128, 150, 300, side - 1, side + 100] {
            let image = downsample(&bytes, pixels).unwrap();
            let expected = pixels.min(side);
            assert_eq!((image.width, image.height), (expected, expected), "{file} at {pixels}");
            let (_, mean) = pixel_difference(&image, &resize(&whole, expected, expected));
            // Measured on the disc cover: 3.1 at 32, 1.5 at 64, 0.5 at 96, 0.6 at 128,
            // then 2.6 at 150 and 1.3 at 300, where colour is no longer decoded larger.
            let allowed = match pixels {
                32 => 3.5,
                64 => 1.8,
                96 | 128 => 0.8,
                _ => 3.0,
            };
            assert!(mean < allowed, "{file} at {pixels}: {mean} from the whole picture made smaller");
        }
    }
    // Not square: the longer side is the request and nothing is squeezed.
    let wide = resize(&downsample(&encoded("blobs-640.jpg"), 640).unwrap(), 120, 80);
    assert_eq!((wide.width, wide.height, wide.bytes()), (120, 80, 120 * 80 * 4));
}

/// The whole path beside the Mac's: the file, decoded for a 96-pixel thumbnail,
/// then read for its colours. ImageIO's decoder and this one round differently,
/// so the pixels and the colours differ a little; the same decoded pixels give
/// the same colours (tests/palette.rs).
///
/// On the cover of 48 coloured discs the accent agrees and so do the five
/// colours, but two of them (a violet and a magenta of nearly equal weight)
/// change places: which of two near-equal colours comes first is the one thing
/// a few bytes' difference can turn. So the colours are also compared each with
/// its nearest.
#[test]
fn a_decoded_cover_gives_nearly_the_macs_colours() {
    let json = fixture();
    for entry in json["decoded"].as_array().unwrap() {
        let (file, name) = (entry["file"].as_str().unwrap(), entry["name"].as_str().unwrap());
        let bytes = std::fs::read(common::fixtures().join(file)).unwrap();
        let image = downsample(&bytes, entry["maxPixels"].as_u64().unwrap() as u32).unwrap();
        assert_eq!((image.width as u64, image.height as u64), (entry["width"].as_u64().unwrap(), entry["height"].as_u64().unwrap()), "{file}");
        let mine = CoverColorExtractor::colors(&image).unwrap();
        let swift = &entry["colors"];
        let theirs: Vec<Rgb> = swift["colors"].as_array().unwrap().iter().map(rgb).collect();
        assert_eq!(mine.is_neutral, swift["isNeutral"].as_bool().unwrap(), "{file}");
        let accent = gap(mine.accent, rgb(&swift["accent"]));
        let in_order = mine.colors.iter().zip(&theirs).map(|(a, b)| gap(*a, *b)).fold(0.0, f64::max);
        let nearest = theirs.iter().map(|b| mine.colors.iter().map(|a| gap(*a, *b)).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max);
        let mut report = format!("{file}: accent within {accent:.4} of the Mac's, colours within {in_order:.4} in order and {nearest:.4} each to its nearest");
        if let Some(kept) = entry["thumbnail"].as_str() {
            // ImageIO's own 96-pixel thumbnail of this file, saved by the harness.
            let thumbnail = downsample(&std::fs::read(common::fixtures().join(kept)).unwrap(), 96).unwrap();
            let (worst, mean) = pixel_difference(&image, &thumbnail);
            report += &format!("; pixels within {worst} of ImageIO's thumbnail (mean {mean:.2})");
            assert!(mean < 1.5, "{file}: {mean}");
            // Their pixels through this crate's reading: the Mac's colours exactly.
            let from_theirs = CoverColorExtractor::colors(&thumbnail).unwrap();
            let exact = from_theirs.colors.iter().zip(&theirs).map(|(a, b)| gap(*a, *b)).fold(gap(from_theirs.accent, rgb(&swift["accent"])), f64::max);
            assert!(exact < 1e-6, "{file}: {exact:e}");
        }
        println!("{report}");
        // A one-channel JPEG has no colour profile; the Mac reads it as gamma 2.2
        // and converts, which this crate doesn't, so its greys can sit a little apart.
        let allowed = if name == "grey-photo-192" { 0.05 } else { 0.02 };
        assert!(accent < allowed && nearest < 0.08, "{file}: {accent} {nearest}");
        if name != "blobs-640" {
            assert!(in_order < allowed, "{file}: {in_order}");
        }
    }
}

#[test]
fn what_is_not_a_cover_is_refused() {
    assert!(matches!(downsample(b"<html>not found</html>", 96), Err(DecodeError::Unsupported)));
    assert!(matches!(downsample(&[], 96), Err(DecodeError::Unsupported)));
    let jpeg = encoded("blobs-640.jpg");
    assert!(matches!(downsample(&jpeg[..2000], 96), Err(DecodeError::Malformed(_))), "a JPEG cut short");
    assert!(matches!(downsample(&jpeg[..3], 96), Err(DecodeError::Malformed(_))));
    let png = encoded("vivid-100.png");
    assert!(matches!(downsample(&png[..200], 96), Err(DecodeError::Malformed(_))), "a PNG cut short");
    assert!(DecodeError::Unsupported.to_string().contains("JPEG"));
}

#[test]
fn resizing_keeps_a_flat_picture_flat_and_stays_in_range() {
    let flat = Image { width: 50, height: 30, pixels: [10u8, 200, 255, 255].repeat(50 * 30) };
    for (width, height) in [(50, 30), (25, 15), (32, 32), (7, 3), (1, 1), (100, 60), (51, 29)] {
        let image = resize(&flat, width, height);
        assert_eq!((image.width, image.height, image.bytes()), (width, height, (width * height * 4) as usize));
        assert!(image.pixels.chunks_exact(4).all(|p| p == [10, 200, 255, 255]), "{width}x{height}");
    }
    // A hard edge overshoots a cubic filter; the bytes stay bytes and colour stays within alpha.
    let mut edge = Image { width: 64, height: 64, pixels: vec![0; 64 * 64 * 4] };
    for (i, p) in edge.pixels.chunks_exact_mut(4).enumerate() {
        if i % 64 >= 32 {
            p.copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    let image = resize(&edge, 40, 40);
    assert!(image.pixels.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    assert_eq!(&image.pixels[..4], [0, 0, 0, 0]);
    assert_eq!(&image.pixels[39 * 4..40 * 4], [255, 255, 255, 255]);
}
