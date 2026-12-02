//! Port of Sources/Floe/Images/CoverPalette.swift and the palette half of
//! CoverAppearance.swift: the colours Tint takes from a cover. Names follow the
//! Swift so the two can be read side by side, and the arithmetic is kept in the
//! same order and in `f64`, as Swift's `Double`: tests/palette.rs holds every
//! result to what the Mac gave for the same pixels.
//!
//! Where Swift's `max(by:)` is ported the loop is written out, because Swift
//! keeps the first of equals and Rust's `max_by` the last.

use crate::decode::{Filter, Image, Pixels, resample};
use std::f64::consts::PI;

/// A colour as red, green and blue, 0…1, encoded as the cover's pixels are (sRGB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl Rgb {
    /// Tint's own colour when there's no cover to take one from: the calm blue
    /// of the Blue accent, so nothing borrows a streaming service's green.
    pub const FALLBACK: Rgb = Rgb { r: 0.32, g: 0.65, b: 1.0 };

    pub const fn new(r: f64, g: f64, b: f64) -> Rgb {
        Rgb { r, g, b }
    }

    pub fn luminance(self) -> f64 {
        0.2126 * OkLab::linear(self.r) + 0.7152 * OkLab::linear(self.g) + 0.0722 * OkLab::linear(self.b)
    }

    /// Black text has more contrast than white above this luminance (WCAG).
    pub fn uses_dark_text(self) -> bool {
        self.luminance() > 0.179
    }

    pub fn distance(self, other: Rgb) -> f64 {
        ((self.r - other.r) * (self.r - other.r) + (self.g - other.g) * (self.g - other.g) + (self.b - other.b) * (self.b - other.b))
            .sqrt()
    }

    /// As `tint-backdrop`'s `Rgb` and a shader take it.
    pub fn to_f32(self) -> [f32; 3] {
        [self.r as f32, self.g as f32, self.b as f32]
    }
}

/// OKLab (Björn Ottosson): perceptual lightness and two opponent axes, so a
/// colour's lightness and chroma can change without its hue drifting the way
/// it does in HSV (blue turning violet as it lightens, yellow going olive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OkLab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

impl OkLab {
    pub const fn new(l: f64, a: f64, b: f64) -> OkLab {
        OkLab { l, a, b }
    }

    /// Swift's `OKLab(l:chroma:hue:)`.
    pub fn polar(l: f64, chroma: f64, hue: f64) -> OkLab {
        OkLab { l, a: chroma * hue.cos(), b: chroma * hue.sin() }
    }

    pub fn from_rgb(c: Rgb) -> OkLab {
        OkLab::from_linear([OkLab::linear(c.r), OkLab::linear(c.g), OkLab::linear(c.b)])
    }

    pub fn from_linear(c: [f64; 3]) -> OkLab {
        let l = (0.4122214708 * c[0] + 0.5363325363 * c[1] + 0.0514459929 * c[2]).cbrt();
        let m = (0.2119034982 * c[0] + 0.6806995451 * c[1] + 0.1073969566 * c[2]).cbrt();
        let s = (0.0883024619 * c[0] + 0.2817188376 * c[1] + 0.6299787005 * c[2]).cbrt();
        OkLab {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        }
    }

    pub fn chroma(self) -> f64 {
        (self.a * self.a + self.b * self.b).sqrt()
    }

    /// Radians; meaningless for greys.
    pub fn hue(self) -> f64 {
        self.b.atan2(self.a)
    }

    /// Linear-light sRGB, unclamped: out-of-gamut colours fall outside 0…1.
    pub fn to_linear(self) -> [f64; 3] {
        let cl = self.l + 0.3963377774 * self.a + 0.2158037573 * self.b;
        let cm = self.l - 0.1055613458 * self.a - 0.0638541728 * self.b;
        let cs = self.l - 0.0894841775 * self.a - 1.2914855480 * self.b;
        let (l3, m3, s3) = (cl * cl * cl, cm * cm * cm, cs * cs * cs);
        [
            4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3,
            -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3,
            -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3,
        ]
    }

    pub fn is_in_gamut(self) -> bool {
        let (c, e) = (self.to_linear(), 0.0001);
        c[0].min(c[1]).min(c[2]) >= -e && c[0].max(c[1]).max(c[2]) <= 1.0 + e
    }

    /// The same lightness and hue with only as much chroma as sRGB can show.
    pub fn in_gamut(self) -> OkLab {
        if self.is_in_gamut() {
            return self;
        }
        let (mut low, mut high) = (0.0, self.chroma());
        let hue = self.hue();
        for _ in 0..14 {
            let mid = (low + high) / 2.0;
            if OkLab::polar(self.l, mid, hue).is_in_gamut() {
                low = mid;
            } else {
                high = mid;
            }
        }
        OkLab::polar(self.l, low, hue)
    }

    pub fn rgb(self) -> Rgb {
        let c = OkLab::new(self.l.clamp(0.0, 1.0), self.a, self.b).in_gamut().to_linear();
        let encode = |x: f64| {
            let x = x.clamp(0.0, 1.0);
            if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
        };
        Rgb { r: encode(c[0]), g: encode(c[1]), b: encode(c[2]) }
    }

    pub fn distance(self, other: OkLab) -> f64 {
        let (dl, da, db) = (self.l - other.l, self.a - other.a, self.b - other.b);
        (dl * dl + da * da + db * db).sqrt()
    }

    /// A new lightness and chroma, same hue.
    pub fn with(self, l: f64, chroma: f64) -> OkLab {
        OkLab::polar(l, chroma.max(0.0), self.hue()).in_gamut()
    }

    /// An sRGB-encoded value as linear light.
    pub fn linear(x: f64) -> f64 {
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    }

    fn add(&mut self, c: OkLab, weight: f64) {
        self.l += c.l * weight;
        self.a += c.a * weight;
        self.b += c.b * weight;
    }
}

/// What `CoverColorExtractor::colors` reads from a cover.
#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    /// The interface accent, at a lightness that reads on the dark glass:
    /// the cover's leading colour, or a light silver for a neutral cover.
    pub accent: Rgb,
    /// `PALETTE_SIZE` distinct colours for the live background, accent first,
    /// each bright enough to glow.
    pub colors: [Rgb; CoverColorExtractor::PALETTE_SIZE],
    /// The cover is black, white or grey (or nearly): the colours are tones.
    pub is_neutral: bool,
    /// The leading colour as it appears on the cover; `None` when neutral.
    pub source: Option<Rgb>,
}

impl Colors {
    /// `colors` as `tint-backdrop`'s `BackgroundConfiguration.colors` takes them;
    /// `is_neutral` is its `neutral`.
    pub fn backdrop_colors(&self) -> [[f32; 3]; CoverColorExtractor::PALETTE_SIZE] {
        self.colors.map(Rgb::to_f32)
    }
}

struct Sample {
    color: OkLab,
    /// Centre bias: the subject usually sits mid-frame, titles at the edges.
    weight: f64,
}

#[derive(Clone, Copy)]
struct Cluster {
    color: OkLab,
    /// Share of the cover's attention, roughly a fraction of its area.
    salience: f64,
}

/// Chromatic hue clusters by salience, plus the neutral tones and their cast.
struct Reading {
    clusters: Vec<Cluster>,
    /// Neutral tones lightest first, with the share of the cover each covers.
    tones: Vec<Cluster>,
    /// The neutral pixels' average a/b, weighted toward the light ones.
    cast: OkLab,
}

impl Reading {
    /// The colour that leads, if any colour is salient enough to.
    fn lead(&self) -> Option<Cluster> {
        self.clusters.first().copied().filter(|c| c.salience >= 0.02 && colourfulness(c.color) >= 0.3)
    }

    /// A cover with no colour that stands out but one consistent tint
    /// (sepia, a violet haze, a blue-black night sky): the tint leads, at
    /// the cover's own lightness. True black and white casts stay far below.
    fn tint(&self) -> Option<Cluster> {
        if self.cast.chroma() < 0.02 {
            return None;
        }
        let lit = self.tones.iter().filter(|t| t.color.l > 0.25);
        let weight = lit.clone().fold(0.0, |sum, t| sum + t.salience);
        let l = if weight > 0.0 { lit.fold(0.0, |sum, t| sum + t.color.l * t.salience) / weight } else { 0.3 };
        // Averaging over every tone dilutes the tint a little; give it back.
        Some(Cluster { color: OkLab::polar(l, self.cast.chroma() * 1.25, self.cast.hue()), salience: weight })
    }

    fn new(samples: &[Sample]) -> Reading {
        const BINS: usize = 36;
        const TONE_BINS: usize = 10;
        let zero = OkLab::new(0.0, 0.0, 0.0);
        let (mut hue, mut hue_sum, mut hue_sum_weight) = ([0.0f64; BINS], [zero; BINS], [0.0f64; BINS]);
        let (mut tone, mut tone_sum) = ([0.0f64; TONE_BINS], [zero; TONE_BINS]);
        let (mut total, mut cast_weight) = (0.0, 0.0);
        let mut reading = Reading { clusters: Vec::new(), tones: Vec::new(), cast: zero };
        for sample in samples {
            let c = sample.color;
            let chroma = c.chroma();
            total += sample.weight;
            let colourful = colourfulness(c);
            if colourful > 0.0 {
                // Vivid colours pop beyond their area; dark ones count, but less.
                let w = colourful * (0.6 + chroma / 0.2).min(1.6) * (0.3 + 0.7 * smoothstep(0.12, 0.55, c.l)) * sample.weight;
                let angle = c.hue() / (2.0 * PI);
                let bin = ((angle - angle.floor()) * BINS as f64) as usize % BINS;
                hue[bin] += w;
                // The cluster's colour leans to its clearest pixels, so a
                // yellow title isn't averaged into the khaki around it.
                hue_sum[bin].add(c, w * chroma);
                hue_sum_weight[bin] += w * chroma;
            }
            let neutral = (1.0 - colourful) * sample.weight;
            if neutral > 0.0 && c.l > 0.06 {
                let bin = (TONE_BINS - 1).min((c.l * TONE_BINS as f64) as usize);
                tone[bin] += neutral;
                tone_sum[bin].add(c, neutral);
                // A cast shows in the light tones; near-black only carries noise.
                let w = neutral * c.l * c.l;
                reading.cast.a += c.a * w;
                reading.cast.b += c.b * w;
                cast_weight += w;
            }
        }
        if total <= 0.0 {
            return reading;
        }
        if cast_weight > 0.0 {
            reading.cast.a /= cast_weight;
            reading.cast.b /= cast_weight;
        }

        // Greedy peaks: take the strongest hue, claim ±15° around it, repeat.
        // A wider window averaged a golden title and green foliage into olive.
        let mut remaining = hue;
        while reading.clusters.len() < 8 {
            let smoothed: [f64; BINS] =
                std::array::from_fn(|i| remaining[(i + BINS - 1) % BINS] + 2.0 * remaining[i] + remaining[(i + 1) % BINS]);
            let mut peak = 0;
            for i in 1..BINS {
                if smoothed[peak] < smoothed[i] {
                    peak = i;
                }
            }
            if !(remaining[peak] > 0.0 || smoothed[peak] > 0.0) {
                break;
            }
            let (mut weight, mut sum_weight, mut sum) = (0.0, 0.0, zero);
            for offset in 0..3 {
                let i = (peak + offset + BINS - 1) % BINS;
                if remaining[i] <= 0.0 {
                    continue;
                }
                weight += remaining[i];
                sum.add(hue_sum[i], 1.0);
                sum_weight += hue_sum_weight[i];
                remaining[i] = 0.0;
            }
            if !(weight > 0.0 && sum_weight > 0.0) {
                break;
            }
            let salience = weight / total;
            if salience < 0.002 {
                break;
            }
            reading.clusters.push(Cluster { color: OkLab::new(sum.l / sum_weight, sum.a / sum_weight, sum.b / sum_weight), salience });
        }
        // Stable, as Swift's sort is in practice: equals keep the order they were found in.
        reading.clusters.sort_by(|x, y| y.salience.total_cmp(&x.salience));

        for i in (0..TONE_BINS).rev() {
            if tone[i] > 0.0 {
                reading.tones.push(Cluster {
                    color: OkLab::new(tone_sum[i].l / tone[i], tone_sum[i].a / tone[i], tone_sum[i].b / tone[i]),
                    salience: tone[i] / total,
                });
            }
        }
        reading
    }
}

/// Reads a cover's colours once, off the interface's thread, from a 32×32 thumbnail.
///
/// Pixels are weighed in OKLab by how much they catch the eye (area, chroma,
/// lightness, a little centre bias), so a small neon mark on black can lead
/// but a speck can't, and deep reds or navies on black still count. A cover
/// whose only colour is one consistent tint (sepia, a violet haze) leads with
/// that tint, as quietly as it is. A cover with no colour at all is neutral:
/// its colours become its own tones (silver, white, greys) with whatever faint
/// warm or cool cast it has. No hue is ever invented, and nothing falls back
/// to a fixed colour while a cover exists.
pub enum CoverColorExtractor {}

impl CoverColorExtractor {
    /// Live backgrounds always get this many colours, so their shaders have fixed slots.
    pub const PALETTE_SIZE: usize = 5;
    /// The side of the thumbnail the colours are read from.
    pub const SIDE: usize = 32;

    /// The colours of a cover of any size, or `None` for an image with no pixels.
    ///
    /// Swift draws the image into a 32×32 sRGB bitmap with Core Graphics at medium
    /// interpolation and reads that. `thumbnail` is this crate's stand-in for the
    /// draw: tests/palette.rs measures how far its pixels are from Core Graphics'
    /// and how far that moves the colours.
    pub fn colors(of: &Image) -> Option<Colors> {
        Some(Self::colors_of_thumbnail(&Self::thumbnail(of)?))
    }

    /// The 32×32 picture `colors` reads, whatever the image's shape (a cover that
    /// isn't square is squeezed, as Swift's draw squeezes it).
    ///
    /// Core Graphics, at the medium interpolation Swift asks for, averages: when
    /// each side is a whole number of times 32 it takes the mean of every run of
    /// pixels across, rounded, then the mean of those down, rounded. That is done
    /// here in the same order, and gives Core Graphics' bytes exactly at 2, 3, 4,
    /// 5, 7 and 8 times (the app's 96-pixel thumbnail is 3) and within one step at
    /// 6, 10 and 20, where it rounds some exact halves the other way. Any other
    /// size is averaged by the area each pixel covers, which was within one step
    /// of Core Graphics at the sizes tried (tests/palette.rs).
    pub fn thumbnail(of: &Image) -> Option<Image> {
        let side = Self::SIDE as u32;
        if of.width == 0 || of.height == 0 || of.pixels.len() < of.width as usize * of.height as usize * 4 {
            return None;
        }
        if !of.width.is_multiple_of(side) || !of.height.is_multiple_of(side) {
            let source = Pixels { width: of.width, height: of.height, channels: 4, data: &of.pixels };
            return Some(resample(&source, side, side, Filter::Box));
        }
        let (across, down) = ((of.width / side) as usize, (of.height / side) as usize);
        let stride = of.width as usize * 4;
        let mut pixels = Vec::with_capacity(Self::SIDE * Self::SIDE * 4);
        let mut sums = [0u32; Self::SIDE * 4];
        for rows in of.pixels.chunks_exact(stride * down).take(Self::SIDE) {
            sums.fill(0);
            for row in rows.chunks_exact(stride) {
                for (sum, run) in sums.chunks_exact_mut(4).zip(row.chunks_exact(across * 4)) {
                    for (c, sum) in sum.iter_mut().enumerate() {
                        let total: u32 = run.iter().skip(c).step_by(4).map(|v| *v as u32).sum();
                        *sum += (total + across as u32 / 2) / across as u32;
                    }
                }
            }
            pixels.extend(sums.iter().map(|sum| ((sum + down as u32 / 2) / down as u32) as u8));
        }
        Some(Image { width: side, height: side, pixels })
    }

    /// The colours of a cover already at 32×32: exactly Swift's from the same bytes.
    /// Alpha is not read; the bytes are taken as premultiplied, which is a
    /// half-transparent pixel as it looks over black.
    pub fn colors_of_thumbnail(thumbnail: &Image) -> Colors {
        assert!(
            thumbnail.width as usize == Self::SIDE && thumbnail.height as usize == Self::SIDE,
            "the colours are read from a {0}x{0} thumbnail",
            Self::SIDE
        );
        let reading = Reading::new(&samples(&thumbnail.pixels));
        let Some(lead) = reading.lead().or_else(|| reading.tint()) else {
            let accent = neutral_accent(reading.cast);
            return Colors { accent: accent.rgb(), colors: neutral_colors(&reading, accent).map(OkLab::rgb), is_neutral: true, source: None };
        };
        Colors {
            accent: accent(lead.color).rgb(),
            colors: chromatic_colors(&reading, lead).map(OkLab::rgb),
            is_neutral: false,
            source: Some(lead.color.rgb()),
        }
    }

    /// The cover's leading colour as it appears there, or `None` for a neutral cover.
    pub fn extract(of: &Image) -> Option<Rgb> {
        Self::colors(of)?.source
    }

    /// The live background's colours for a cover; `accent`'s shades stand in
    /// only when the image can't be read.
    pub fn palette(of: &Image, accent: Rgb) -> [Rgb; Self::PALETTE_SIZE] {
        Self::colors(of).map(|c| c.colors).unwrap_or_else(|| Self::shades(accent))
    }

    /// Five shades of one colour, itself first: darker, lighter and paler
    /// neighbours a few degrees of hue apart, so a fixed accent still fills
    /// every slot without borrowing hues it doesn't have.
    pub fn shades(of: Rgb) -> [Rgb; Self::PALETTE_SIZE] {
        fill(Vec::new(), glow(OkLab::from_rgb(of))).map(OkLab::rgb)
    }

    /// Text, icons and the visualizer on the dark glass: lifted to where the
    /// system's dark-mode colours sit (reds and blues stay vivid lower down,
    /// about L 0.62; others need 0.72), saturation and hue kept.
    pub fn highlight(of: Rgb) -> Rgb {
        let c = OkLab::from_rgb(of);
        let lowest = if c.chroma() < 0.03 { 0.72 } else { 0.62f64.max(cusp_lightness(c.hue()).min(0.72)) };
        if c.l >= lowest {
            return of;
        }
        lifted(c, lowest, 1.0).rgb()
    }

    /// Hue (0…1), saturation and value.
    pub fn hsv(c: Rgb) -> (f64, f64, f64) {
        let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
        let d = max - min;
        let mut h = 0.0;
        if d > 0.0 {
            h = if max == c.r {
                ((c.g - c.b) / d) % 6.0
            } else if max == c.g {
                (c.b - c.r) / d + 2.0
            } else {
                (c.r - c.g) / d + 4.0
            };
            h /= 6.0;
            if h < 0.0 {
                h += 1.0;
            }
        }
        (h, if max == 0.0 { 0.0 } else { d / max }, max)
    }
}

// MARK: - Turning the reading into colours

/// The interface accent from the cover's colour. Saturated colours may
/// stay deep, down to where their hue is most vivid (a deep red or royal
/// blue pill with white text still reads as the cover); dusty ones are
/// lifted further, or they'd read as mud. Yellows and greens only look
/// like themselves when light; lower down they turn olive.
fn accent(source: OkLab) -> OkLab {
    let cusp = cusp_lightness(source.hue());
    let lowest = 0.5f64.min(cusp).max(cusp - 0.12) + 0.2 * (1.0 - smoothstep(0.25, 0.6, saturation(source)));
    lifted(source, lowest.min(0.88), 0.9)
}

/// A colour as a background light: bright enough to glow, as vivid as
/// it is on the cover.
fn glow(c: OkLab) -> OkLab {
    if c.chroma() < 0.03 {
        return c.with(c.l.clamp(0.55, 0.95), c.chroma());
    }
    let cusp = cusp_lightness(c.hue());
    let lowest = 0.6f64.min(cusp + 0.05).max(cusp - 0.12) + 0.1 * (1.0 - smoothstep(0.25, 0.6, saturation(c)));
    lifted(c, lowest.min(0.88), 0.9)
}

/// Moves a colour into a lightness range keeping its saturation: its
/// chroma as a share of the most sRGB can show at that lightness and hue,
/// so a deep navy lifts to a clear blue rather than a grey-blue.
fn lifted(c: OkLab, lower: f64, upper: f64) -> OkLab {
    let l = c.l.max(lower).min(upper);
    if (l - c.l).abs() <= 0.001 {
        return c.in_gamut();
    }
    let chroma = (saturation(c) * max_chroma(l, c.hue())).min(c.chroma() * 1.8).min(0.26);
    c.with(l, chroma)
}

/// Chroma as a share of the most sRGB can show at this lightness and hue.
fn saturation(c: OkLab) -> f64 {
    (c.chroma() / max_chroma(c.l, c.hue()).max(0.001)).min(1.0)
}

fn max_chroma(l: f64, hue: f64) -> f64 {
    OkLab::polar(l, 0.4, hue).in_gamut().chroma()
}

/// The lightness where a hue is most vivid in sRGB: about 0.45 for blue,
/// 0.63 for red, 0.87 for green, 0.97 for yellow.
fn cusp_lightness(hue: f64) -> f64 {
    let (mut best_l, mut best_chroma) = (0.5, 0.0);
    for step in 0..=28 {
        let l = 0.3 + step as f64 * 0.025;
        let chroma = max_chroma(l, hue);
        if chroma > best_chroma {
            (best_l, best_chroma) = (l, chroma);
        }
    }
    best_l
}

/// A neutral cover's accent: a light silver carrying the cover's cast,
/// barely warm or cool, never a colour of its own.
fn neutral_accent(cast: OkLab) -> OkLab {
    let chroma = cast.chroma();
    OkLab::polar(0.9, if chroma < 0.004 { 0.0 } else { chroma.min(0.02) }, cast.hue()).in_gamut()
}

/// The leading colour, then the cover's other colours by salience, then
/// one of its light neutral tones if it has plenty, then shades of the lead.
fn chromatic_colors(reading: &Reading, lead: Cluster) -> [OkLab; CoverColorExtractor::PALETTE_SIZE] {
    let mut chosen = vec![glow(lead.color)];
    let floor = 0.006f64.max(lead.salience * 0.06);
    for cluster in reading.clusters.iter().skip(1) {
        if chosen.len() >= CoverColorExtractor::PALETTE_SIZE || cluster.salience < floor || colourfulness(cluster.color) < 0.3 {
            continue;
        }
        let color = glow(cluster.color);
        if chosen.iter().all(|c| c.distance(color) > 0.05) {
            chosen.push(color);
        }
    }
    // A white or silver ground is part of the cover's look; black isn't a light.
    let lights = reading.tones.iter().filter(|t| t.color.l > 0.65 && t.color.chroma() < 0.03);
    let light_share = lights.clone().fold(0.0, |sum, t| sum + t.salience);
    let mut light: Option<&Cluster> = None;
    for tone in lights {
        if light.is_none_or(|best| best.salience < tone.salience) {
            light = Some(tone);
        }
    }
    if let Some(light) = light.filter(|_| chosen.len() < CoverColorExtractor::PALETTE_SIZE && light_share >= 0.25) {
        let tone = neutral(light.color);
        if chosen.iter().all(|c| c.distance(tone) > 0.06) {
            chosen.push(tone);
        }
    }
    fill(chosen, glow(lead.color))
}

/// The accent's silver, then the cover's own tones lightest first, then
/// lighter and darker silvers. Each keeps its own faint cast.
fn neutral_colors(reading: &Reading, accent: OkLab) -> [OkLab; CoverColorExtractor::PALETTE_SIZE] {
    let mut chosen = vec![accent];
    for tone in &reading.tones {
        if chosen.len() >= CoverColorExtractor::PALETTE_SIZE || tone.salience < 0.03 || tone.color.l <= 0.25 {
            continue;
        }
        // Map the cover's tones into lights; black is the dark around them, not a light.
        let color = neutral(tone.color).with(0.5 + 0.45 * tone.color.l, tone.color.chroma().min(0.025));
        if chosen.iter().all(|c| c.distance(color) > 0.06) {
            chosen.push(color);
        }
    }
    fill(chosen, accent)
}

/// A tone kept neutral: its own faint cast, no more.
fn neutral(c: OkLab) -> OkLab {
    c.with(c.l.clamp(0.55, 0.95), c.chroma().min(0.025))
}

/// Tops `chosen` up to `PALETTE_SIZE` from `base` and its neighbours: in
/// their designed order while they stand apart, then whichever is least
/// like the colours already chosen, so no slot repeats another.
fn fill(mut chosen: Vec<OkLab>, base: OkLab) -> [OkLab; CoverColorExtractor::PALETTE_SIZE] {
    let mut pool = vec![base];
    pool.extend(neighbours(base));
    let gap = |chosen: &[OkLab], c: OkLab| chosen.iter().map(|x| x.distance(c)).fold(None, |m: Option<f64>, d| Some(m.map_or(d, |m| m.min(d)))).unwrap_or(1.0);
    while chosen.len() < CoverColorExtractor::PALETTE_SIZE && !pool.is_empty() {
        let pick = pool.iter().position(|c| gap(&chosen, *c) > 0.045).unwrap_or_else(|| {
            let mut best = 0;
            for i in 1..pool.len() {
                if gap(&chosen, pool[best]) < gap(&chosen, pool[i]) {
                    best = i;
                }
            }
            best
        });
        chosen.push(pool.remove(pick));
    }
    while chosen.len() < CoverColorExtractor::PALETTE_SIZE {
        chosen.push(base);
    }
    std::array::from_fn(|i| chosen[i])
}

/// Darker, lighter, paler and richer versions of `base`, with at most 6°
/// of hue drift so they stay the same colour. A step that would leave the
/// range a background light can use goes the other way instead, so a deep
/// blue near the bottom of the range still gets four neighbours.
fn neighbours(base: OkLab) -> Vec<OkLab> {
    let degree = PI / 180.0;
    let range = 0.45..=0.96;
    let steps: [(f64, f64, f64); 7] =
        [(-0.12, 1.08, -4.0), (0.1, 0.75, 5.0), (-0.06, 0.78, 6.0), (0.17, 0.5, -5.0), (-0.22, 1.1, -3.0), (-0.3, 1.0, 4.0), (0.06, 0.55, -6.0)];
    let (chroma, hue) = (base.chroma(), base.hue());
    steps
        .iter()
        .filter_map(|&(l, c, h)| {
            let l = [base.l + l, base.l - l].into_iter().find(|l| range.contains(l))?;
            Some(OkLab::polar(l, chroma * c, hue + h * degree).in_gamut())
        })
        .collect()
}

/// The thumbnail's pixels as OKLab, each with its centre bias.
fn samples(pixels: &[u8]) -> Vec<Sample> {
    let side = CoverColorExtractor::SIDE;
    let linear: [f64; 256] = std::array::from_fn(|i| OkLab::linear(i as f64 / 255.0));
    let centre = (side - 1) as f64 / 2.0;
    (0..side * side)
        .map(|i| {
            let p = i * 4;
            let (dx, dy) = (((i % side) as f64 - centre) / centre, ((i / side) as f64 - centre) / centre);
            Sample {
                color: OkLab::from_linear([linear[pixels[p] as usize], linear[pixels[p + 1] as usize], linear[pixels[p + 2] as usize]]),
                weight: 1.0 - 0.35 * ((dx * dx + dy * dy) / 2.0).min(1.0),
            }
        })
        .collect()
}

/// 0 for a grey, 1 for a clear colour. Light colours show their chroma
/// sooner (a pastel at 0.04 is plainly tinted; a near-black at 0.04 is noise).
fn colourfulness(c: OkLab) -> f64 {
    let light = smoothstep(0.55, 0.95, c.l);
    smoothstep(0.03 - 0.005 * light, 0.09 - 0.025 * light, c.chroma())
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What the pages and the live background take from one cover (Swift's `CoverPalette`).
#[derive(Clone, Debug, PartialEq)]
pub struct CoverPalette {
    /// The interface accent, already readable on the dark glass: the cover's
    /// colour, a light silver for a black-and-white cover, or a fixed accent.
    pub rgb: Rgb,
    /// Distinct cover colours for the live background, accent first; shades of
    /// the accent when there's no cover to read them from.
    pub colors: [Rgb; CoverColorExtractor::PALETTE_SIZE],
    /// The cover has no colour of its own (black, white, grey): `rgb` is a
    /// silver and `colors` are the cover's tones with their faint cast.
    pub is_neutral: bool,
    /// The accent lightened for small text, icons and strokes on the dark glass,
    /// keeping its hue (lifting toward white turned deep reds dusty pink).
    pub highlight: Rgb,
}

impl CoverPalette {
    /// A fixed accent and its shades, for when there is no cover.
    pub fn new(rgb: Rgb) -> CoverPalette {
        CoverPalette { rgb, colors: CoverColorExtractor::shades(rgb), is_neutral: false, highlight: CoverColorExtractor::highlight(rgb) }
    }

    /// A cover's palette, or Tint's blue when the cover can't be read
    /// (`CoverAppearance.palette(of:)`).
    pub fn of(image: &Image) -> CoverPalette {
        CoverColorExtractor::colors(image).map(|c| CoverPalette::from(&c)).unwrap_or_default()
    }

    /// Black or white, whichever reads on the accent.
    pub fn on_accent(&self) -> Rgb {
        if self.rgb.uses_dark_text() { Rgb::new(0.0, 0.0, 0.0) } else { Rgb::new(1.0, 1.0, 1.0) }
    }

    /// One of Settings' four fixed accents ("blue" for anything unknown).
    pub fn fixed(name: &str) -> CoverPalette {
        CoverPalette::new(match name {
            "green" => Rgb::new(0.12, 0.84, 0.38),
            "violet" => Rgb::new(0.73, 0.5, 1.0),
            "amber" => Rgb::new(1.0, 0.7, 0.3),
            _ => Rgb::FALLBACK,
        })
    }

    /// `colors` as `tint-backdrop`'s `BackgroundConfiguration.colors` takes them.
    pub fn backdrop_colors(&self) -> [[f32; 3]; CoverColorExtractor::PALETTE_SIZE] {
        self.colors.map(Rgb::to_f32)
    }
}

impl Default for CoverPalette {
    fn default() -> CoverPalette {
        CoverPalette::new(Rgb::FALLBACK)
    }
}

impl From<&Colors> for CoverPalette {
    fn from(cover: &Colors) -> CoverPalette {
        CoverPalette {
            rgb: cover.accent,
            colors: cover.colors,
            is_neutral: cover.is_neutral,
            highlight: CoverColorExtractor::highlight(cover.accent),
        }
    }
}
