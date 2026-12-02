//! The cover colours against the Mac's. tests/fixtures/palette.json holds what
//! Swift's `CoverColorExtractor` gave for the covers of tests/common and for the
//! covers the Mac's own test draws, with the 32×32 pixels Core Graphics handed it.
//!
//! Three things are told apart:
//! 1. the same 32×32 pixels in, the same colours out (the port of the maths);
//! 2. the same cover in, the same 32×32 pixels (the stand-in for Core Graphics' draw);
//! 3. the same file in, the same colours (the decoders, in tests/decode.rs).
//!
//! `cargo test -p tint-artwork --test palette -- --nocapture` prints the differences.

mod common;

use serde_json::Value;
use tint_artwork::decode::{Image, downsample};
use tint_artwork::palette::{Colors, CoverColorExtractor, CoverPalette, OkLab, Rgb};

/// How far a colour component (0…1) may be from Swift's when both read the same
/// pixels: a four-thousandth of one step of an 8-bit display. On the Mac the two
/// agree to the last bit or two of a `Double`; the allowance is for another
/// machine's `cbrt`, `pow` and `atan2`.
const SAME_PIXELS: f64 = 1e-6;

fn fixture() -> Value {
    serde_json::from_str(&std::fs::read_to_string(common::fixtures().join("palette.json")).unwrap()).unwrap()
}

fn entries<'a>(json: &'a Value, section: &str) -> &'a Vec<Value> {
    json[section].as_array().unwrap()
}

fn rgb(value: &Value) -> Rgb {
    let c: Vec<f64> = value.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    Rgb::new(c[0], c[1], c[2])
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

/// The 32×32 pixels Core Graphics gave Swift's extractor for this entry.
fn core_graphics(entry: &Value) -> Image {
    Image { width: 32, height: 32, pixels: unhex(entry["cg32"].as_str().unwrap()) }
}

fn swift(entry: &Value) -> (Colors, Rgb) {
    let c = &entry["colors"];
    let colors: Vec<Rgb> = c["colors"].as_array().unwrap().iter().map(rgb).collect();
    let colors = Colors {
        accent: rgb(&c["accent"]),
        colors: std::array::from_fn(|i| colors[i]),
        is_neutral: c["isNeutral"].as_bool().unwrap(),
        source: c.get("source").filter(|s| !s.is_null()).map(rgb),
    };
    (colors, rgb(&c["highlight"]))
}

fn gap(a: Rgb, b: Rgb) -> f64 {
    (a.r - b.r).abs().max((a.g - b.g).abs()).max((a.b - b.b).abs())
}

/// The largest difference in any component of the accent, the five colours, the
/// source and the highlight; infinite when the neutral verdict differs.
fn difference(mine: &Colors, theirs: &(Colors, Rgb)) -> f64 {
    let (swift, highlight) = theirs;
    if mine.is_neutral != swift.is_neutral || mine.source.is_some() != swift.source.is_some() {
        return f64::INFINITY;
    }
    let mut worst = gap(mine.accent, swift.accent).max(gap(CoverColorExtractor::highlight(mine.accent), *highlight));
    for (a, b) in mine.colors.iter().zip(&swift.colors) {
        worst = worst.max(gap(*a, *b));
    }
    if let (Some(a), Some(b)) = (mine.source, swift.source) {
        worst = worst.max(gap(a, b));
    }
    worst
}

/// How far two pictures' bytes are apart: the largest difference and the mean.
fn pixel_difference(a: &[u8], b: &[u8]) -> (u8, f64) {
    assert_eq!(a.len(), b.len());
    let (mut worst, mut total) = (0, 0u64);
    for (x, y) in a.iter().zip(b) {
        worst = worst.max(x.abs_diff(*y));
        total += x.abs_diff(*y) as u64;
    }
    (worst, total as f64 / a.len() as f64)
}

fn image(cover: &common::Cover) -> Image {
    Image { width: cover.width, height: cover.height, pixels: cover.pixels.clone() }
}

#[test]
fn the_covers_are_the_ones_the_mac_read() {
    let json = fixture();
    let covers = common::covers();
    assert_eq!(covers.len(), entries(&json, "covers").len());
    for (cover, entry) in covers.iter().zip(entries(&json, "covers")) {
        assert_eq!(cover.name, entry["name"].as_str().unwrap());
        assert_eq!(common::fnv(&cover.pixels), entry["fnv"].as_str().unwrap(), "{}: write the fixtures again (tests/fixtures/README.md)", cover.name);
    }
}

#[test]
fn the_same_pixels_give_swifts_colours() {
    let json = fixture();
    let (mut worst, mut count) = (0f64, 0);
    for section in ["covers", "synthetic", "decoded"] {
        for entry in entries(&json, section) {
            let mine = CoverColorExtractor::colors_of_thumbnail(&core_graphics(entry));
            let d = difference(&mine, &swift(entry));
            assert!(d <= SAME_PIXELS, "{}: {d:e} from Swift\n mine {mine:?}\n swift {:?}", entry["name"], swift(entry).0);
            worst = worst.max(d);
            count += 1;
        }
    }
    println!("same 32x32 pixels: {count} covers, largest difference from Swift {worst:e}");
}

#[test]
fn shades_highlights_and_colour_maths_are_swifts() {
    let json = fixture();
    let mut worst = 0f64;
    for entry in entries(&json, "shades") {
        let base = rgb(&entry["of"]);
        let shades = CoverColorExtractor::shades(base);
        for (mine, theirs) in shades.iter().zip(entry["shades"].as_array().unwrap()) {
            worst = worst.max(gap(*mine, rgb(theirs)));
        }
        worst = worst.max(gap(CoverColorExtractor::highlight(base), rgb(&entry["highlight"])));
        worst = worst.max((base.luminance() - entry["luminance"].as_f64().unwrap()).abs());
        assert_eq!(base.uses_dark_text(), entry["usesDarkText"].as_bool().unwrap(), "{base:?}");
        let (h, s, v) = CoverColorExtractor::hsv(base);
        worst = worst.max(gap(Rgb::new(h, s, v), rgb(&entry["hsv"])));
        let lab = OkLab::from_rgb(base);
        worst = worst.max(gap(Rgb::new(lab.l, lab.a, lab.b), rgb(&entry["oklab"])));
        worst = worst.max(gap(lab.rgb(), rgb(&entry["roundTrip"])));
        assert!(worst <= SAME_PIXELS, "{base:?}: {worst:e} from Swift");
        // A fixed accent's palette is its shades and its highlight.
        let palette = CoverPalette::new(base);
        assert_eq!((palette.colors, palette.highlight, palette.is_neutral), (shades, CoverColorExtractor::highlight(base), false));
    }
    println!("shades, highlights, luminance, HSV and OKLab of {} colours: largest difference {worst:e}", entries(&json, "shades").len());
}

/// tint-backdrop's `FALLBACK_SHADES`, which that crate holds to the Mac's values:
/// what this crate hands a live background must be those very numbers.
#[test]
fn the_fallback_palette_is_the_backdrops() {
    let backdrop: [[f32; 3]; 5] = [
        [0.32000005, 0.65, 0.99999994],
        [0.0, 0.5097434, 0.8428904],
        [0.605116, 0.7689908, 1.0],
        [0.37641847, 0.5672776, 0.84947467],
        [0.7241442, 0.8660436, 1.0],
    ];
    let palette = CoverPalette::default();
    assert_eq!(palette, CoverPalette::fixed("blue"));
    assert_eq!(palette, CoverPalette::fixed("anything else"));
    assert_eq!(palette.rgb, Rgb::FALLBACK);
    for (mine, theirs) in palette.backdrop_colors().iter().zip(&backdrop) {
        for i in 0..3 {
            assert!((mine[i] - theirs[i]).abs() <= 1e-6, "{mine:?} is not {theirs:?}");
        }
    }
    assert!(palette.rgb.uses_dark_text() && palette.on_accent() == Rgb::new(0.0, 0.0, 0.0));
    assert_ne!(CoverPalette::fixed("green"), CoverPalette::fixed("amber"));
}

/// The stand-in for Core Graphics' draw. At 32 the cover is read as it is; at the
/// app's 96 the bytes are Core Graphics' own, so the colours are Swift's; at
/// every other size tried (192 and 640, and 100 and 120x80, which 32 doesn't
/// divide) a byte here and there is one step off, and the colours with it.
#[test]
fn the_thumbnail_is_core_graphics_at_the_apps_size() {
    let json = fixture();
    let covers = common::covers();
    let (mut exact, mut worst_exact) = (0, 0f64);
    for (cover, entry) in covers.iter().zip(entries(&json, "covers")) {
        let thumbnail = CoverColorExtractor::thumbnail(&image(cover)).unwrap();
        let (worst, mean) = pixel_difference(&thumbnail.pixels, &core_graphics(entry).pixels);
        let colors = CoverColorExtractor::colors(&image(cover)).unwrap();
        let d = difference(&colors, &swift(entry));
        if cover.width.max(cover.height) <= 96 && cover.width % 32 == 0 && cover.height % 32 == 0 {
            assert_eq!(worst, 0, "{}: the thumbnail must be Core Graphics' bytes", cover.name);
            assert!(d <= SAME_PIXELS, "{}: {d:e}", cover.name);
            exact += 1;
            worst_exact = worst_exact.max(d);
        } else {
            println!("{} ({}x{}): pixels within {worst} of Core Graphics' (mean {mean:.3}), colours within {d:.4}", cover.name, cover.width, cover.height);
            assert!(worst <= 1 && d < 0.002, "{}: {worst} {mean} {d}", cover.name);
        }
    }
    println!("{exact} covers at 32, 64 and 96 pixels: Core Graphics' bytes exactly, colours within {worst_exact:e}");
    assert!(exact >= 30);
    // No pixels, no colours; and the shades stand in.
    let empty = Image { width: 0, height: 0, pixels: Vec::new() };
    assert!(CoverColorExtractor::colors(&empty).is_none() && CoverColorExtractor::extract(&empty).is_none());
    assert_eq!(CoverColorExtractor::palette(&empty, Rgb::FALLBACK), CoverColorExtractor::shades(Rgb::FALLBACK));
    assert_eq!(CoverPalette::of(&empty), CoverPalette::default());
    let cover = image(&common::cover("vivid"));
    let colors = CoverColorExtractor::colors(&cover).unwrap();
    assert_eq!(CoverColorExtractor::extract(&cover), colors.source);
    assert_eq!(CoverColorExtractor::palette(&cover, Rgb::FALLBACK), colors.colors);
    assert_eq!(CoverPalette::of(&cover), CoverPalette::from(&colors));
    assert_eq!(colors.backdrop_colors()[0], colors.colors[0].to_f32());
}

// MARK: - Tests/PaletteTests.swift, on the covers it draws

enum Expect {
    Neutral,
    /// The accent's OKLCH hue lies in this range of degrees.
    Hue(f64, f64),
    /// Soft: low chroma and light.
    Pastel,
    /// At least this many distinct hue families among the colours.
    Varied(usize),
}

fn expectation(text: &str) -> Expect {
    let words: Vec<&str> = text.split(' ').collect();
    match words[0] {
        "neutral" => Expect::Neutral,
        "hue" => Expect::Hue(words[1].parse().unwrap(), words[2].parse().unwrap()),
        "pastel" => Expect::Pastel,
        "varied" => Expect::Varied(words[1].parse().unwrap()),
        other => panic!("unknown expectation {other}"),
    }
}

fn hue_degrees(c: OkLab) -> f64 {
    let degrees = c.hue() * 180.0 / std::f64::consts::PI;
    if degrees < 0.0 { degrees + 360.0 } else { degrees }
}

fn hue_gap(x: OkLab, y: OkLab) -> f64 {
    let gap = (hue_degrees(x) - hue_degrees(y)).abs() % 360.0;
    gap.min(360.0 - gap)
}

fn closest_pair(colors: &[OkLab]) -> f64 {
    let mut closest = f64::INFINITY;
    for i in 0..colors.len() {
        for j in i + 1..colors.len() {
            closest = closest.min(colors[i].distance(colors[j]));
        }
    }
    closest
}

/// `PaletteTests.check`: what must hold for any cover, then what this one was drawn to show.
fn check(name: &str, cover: &Colors, expect: &Expect) {
    let accent = OkLab::from_rgb(cover.accent);
    let colors = cover.colors.map(OkLab::from_rgb);
    let closest = closest_pair(&colors);
    assert!(closest > 0.03, "{name}: colours must be distinct (closest pair {closest})");
    assert!(
        colors[0].distance(accent) < 0.25 && (accent.chroma() < 0.03 || hue_gap(colors[0], accent) < 12.0),
        "{name}: the accent must lead the palette"
    );
    assert!(colors.iter().all(|c| c.l >= 0.44), "{name}: every slot must be able to glow");
    let highlight_rgb = CoverColorExtractor::highlight(cover.accent);
    let highlight = OkLab::from_rgb(highlight_rgb);
    // AA text contrast against the window's base colour.
    let on_base = (highlight_rgb.luminance() + 0.05) / (Rgb::new(0.045, 0.05, 0.06).luminance() + 0.05);
    assert!(on_base >= 4.5, "{name}: the highlight must read on dark glass (contrast {on_base})");
    assert!(accent.chroma() < 0.03 || hue_gap(highlight, accent) < 4.0, "{name}: the highlight must keep the accent's hue");
    let luminance = cover.accent.luminance();
    let contrast = if cover.accent.uses_dark_text() { (luminance + 0.05) / 0.05 } else { 1.05 / (luminance + 0.05) };
    assert!(contrast >= 4.5, "{name}: text on the accent must have contrast ({contrast})");
    assert!(cover.accent != Rgb::new(0.12, 0.84, 0.38) && cover.accent != Rgb::FALLBACK, "{name}: a cover never falls back to a fixed accent");
    match *expect {
        Expect::Neutral => {
            assert!(cover.is_neutral && cover.source.is_none(), "{name}: must read as neutral");
            assert!(colors.iter().all(|c| c.chroma() <= 0.03), "{name}: a neutral cover gets no saturated hue");
            assert!(accent.l >= 0.85, "{name}: a neutral accent is a light silver");
        }
        Expect::Hue(from, to) => {
            let degrees = hue_degrees(accent);
            assert!(!cover.is_neutral && (from..=to).contains(&degrees), "{name}: accent hue {degrees:.0}° must be in {from}...{to}");
            assert!(
                colors.iter().filter(|c| c.chroma() > 0.04).all(|c| hue_gap(*c, accent) < 30.0),
                "{name}: a one-colour cover's shades stay in its hue"
            );
        }
        Expect::Pastel => assert!(!cover.is_neutral && accent.chroma() < 0.12 && accent.l > 0.75, "{name}: a pastel cover stays soft"),
        Expect::Varied(count) => {
            let mut families: Vec<i64> = colors.iter().filter(|c| c.chroma() > 0.05).map(|c| (hue_degrees(*c) / 30.0) as i64).collect();
            families.sort();
            families.dedup();
            assert!(families.len() >= count, "{name}: a multicoloured cover must give {count} hues, got {}", families.len());
        }
    }
    // Green is fine when the cover has it; it must never appear from nowhere.
    if matches!(*expect, Expect::Hue(from, to) if from <= 165.0 && to >= 120.0) {
        return;
    }
    assert!(
        colors.iter().all(|c| c.chroma() < 0.05 || !(125.0..=160.0).contains(&hue_degrees(*c))),
        "{name}: no green the cover doesn't have"
    );
}

/// The Mac's seventeen drawn covers (black with type, black with a little deep
/// colour, greys, pastel, vivid, sepia), as PNGs the harness saved: its checks
/// hold for the colours from Core Graphics' pixels and from this crate's own.
#[test]
fn the_macs_palette_checks_hold() {
    let json = fixture();
    let (mut worst_pixel, mut worst_colour) = (0u8, 0f64);
    for entry in entries(&json, "synthetic") {
        let name = entry["name"].as_str().unwrap();
        let expect = expectation(entry["expect"].as_str().unwrap());
        check(name, &CoverColorExtractor::colors_of_thumbnail(&core_graphics(entry)), &expect);

        let file = std::fs::read(common::fixtures().join(entry["file"].as_str().unwrap())).unwrap();
        let cover = downsample(&file, 192).unwrap();
        assert_eq!((cover.width, cover.height), (192, 192));
        assert_eq!(common::fnv(&cover.pixels), entry["fnv"].as_str().unwrap(), "{name}: the PNG must decode to the pixels the Mac drew");
        let colors = CoverColorExtractor::colors(&cover).unwrap();
        check(name, &colors, &expect);
        let (pixels, _) = pixel_difference(&CoverColorExtractor::thumbnail(&cover).unwrap().pixels, &core_graphics(entry).pixels);
        let d = difference(&colors, &swift(entry));
        assert!(pixels <= 1 && d < 0.01, "{name}: pixels {pixels}, colours {d}");
        worst_pixel = worst_pixel.max(pixels);
        worst_colour = worst_colour.max(d);
    }
    println!(
        "{} of the Mac's drawn covers at 192 pixels: thumbnail within {worst_pixel} of Core Graphics', colours within {worst_colour:.5} of Swift's",
        entries(&json, "synthetic").len()
    );
}

/// `PaletteTests.shadeChecks`.
#[test]
fn shades_fill_every_slot_and_keep_the_hue() {
    for (name, base) in [
        ("green", Rgb::new(0.12, 0.84, 0.38)),
        ("blue", Rgb::FALLBACK),
        ("violet", Rgb::new(0.73, 0.5, 1.0)),
        ("amber", Rgb::new(1.0, 0.7, 0.3)),
    ] {
        let shades = CoverColorExtractor::shades(base).map(OkLab::from_rgb);
        assert_eq!(shades.len(), CoverColorExtractor::PALETTE_SIZE, "{name}: shades must fill every slot");
        assert!(shades.iter().all(|c| hue_gap(*c, OkLab::from_rgb(base)) < 20.0), "{name}: shades must keep the hue");
        let closest = closest_pair(&shades);
        assert!(closest > 0.04, "{name}: shades must differ (closest pair {closest})");
        assert_eq!(CoverPalette::fixed(name).colors.map(OkLab::from_rgb), shades);
    }
    let grey = CoverColorExtractor::shades(Rgb::new(0.8, 0.8, 0.8)).map(OkLab::from_rgb);
    assert!(grey.iter().all(|c| c.chroma() < 0.01), "grey shades stay grey");
    assert!(Rgb::FALLBACK.uses_dark_text(), "the default accent takes dark text");
}
