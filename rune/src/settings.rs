//! What the listener has set, as plain data: the Mac app's `AppSettings` and
//! `VisualSettings` in one, with its ranges and most of its defaults.
//!
//! Views change it in place and read it back; whoever hosts the window sees that
//! it changed and keeps it. A file from another version always opens: a field it
//! lacks, or holds something strange in, takes its default.

use crate::backdrop::Backdrop;
use crate::faces::Face;
use crate::fx::Metal;
use crate::theme::Scale;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::ops::RangeInclusive;
use tint_history::Period;

mod heading;
pub use heading::{Behind, Heading, Knob};

/// Reads a choice, or its default when the file names one this build doesn't have.
pub(crate) fn known<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(deserializer: D) -> Result<T, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

macro_rules! choices {
    ($(#[$about:meta])* $name:ident { $($(#[$each:meta])* $variant:ident => $label:literal),+ $(,)? }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { $($(#[$each])* $variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// Its name in the interface, in English: the key it is translated by.
            pub fn label(self) -> &'static str {
                match self { $($name::$variant => $label),+ }
            }
        }
    };
}
pub(crate) use choices;

choices! {
    Language { #[default] System => "System", English => "English", Ukrainian => "Українська" }
}

choices! {
    /// How large the window draws its type, spacing and artwork. Said in the interface as shares of the
    /// usual one: six sizes have no six names that tell which is the larger.
    Size { Small => "80%", Compact => "90%", #[default] Standard => "100%", Large => "110%", Larger => "125%", Huge => "150%" }
}

impl Size {
    /// Windows already makes a point as large as the Mac's Standard one, so
    /// there Standard is the Mac's Compact.
    pub fn scale(self) -> Scale {
        match (self, cfg!(windows)) {
            (Size::Small, true) => Scale::TINY,
            (Size::Small, false) | (Size::Compact, true) => Scale::SMALL,
            (Size::Compact, false) | (Size::Standard, true) => Scale::COMPACT,
            (Size::Standard, false) | (Size::Large, true) => Scale::STANDARD,
            (Size::Large, false) | (Size::Larger, true) => Scale::LARGE,
            (Size::Larger, false) => Scale::LARGER,
            (Size::Huge, true) => Scale::HUGE,
            (Size::Huge, false) => Scale::HUGEST,
        }
    }
}

choices! {
    /// What the library in the sidebar is sorted by.
    Shelving { #[default] Recents => "Recents", Name => "Alphabetical", Creator => "Creator" }
}

choices! {
    Accent { Green => "Green", #[default] Blue => "Blue", Violet => "Violet", Amber => "Amber" }
}

impl Accent {
    /// `CoverPalette.fixed` on the Mac.
    pub fn color(self) -> u32 {
        match self {
            Accent::Green => 0x1fd661,
            Accent::Blue => 0x56aaff,
            Accent::Violet => 0xba80ff,
            Accent::Amber => 0xffb34d,
        }
    }
}

choices! {
    /// Where the visualizer is: round the cover, or a strip under it.
    Style { #[default] Circular => "Circular", Normal => "Strip" }
}

choices! {
    Shape { #[default] Rays => "Rays", Bars => "Bars", Wave => "Wave" }
}

choices! {
    /// How Now Playing shows the cover.
    CoverShape { #[default] Disc => "Disc", Card => "Card" }
}

choices! {
    /// What the playhead on Now Playing looks like (`backdrop::playhead`).
    Playhead {
        #[default]
        Dots => "Dots",
        Sand => "Sand",
        String => "String",
        Prism => "Prism",
        Ridge => "Ridge",
        Mercury => "Mercury",
    }
}

impl Playhead {
    /// The same in a sentence.
    pub fn about(self) -> &'static str {
        match self {
            Playhead::Dots => "Bars where the song is now. Every other place in it is a dot.",
            Playhead::Sand => "The song pours sand as it plays, and more of it where it is louder.",
            Playhead::String => "A string held down at the playhead. The loudest notes decide how it swings.",
            Playhead::Prism => "White light runs up to a small prism, which splits it into what you hear: bass red, treble violet.",
            Playhead::Ridge => "How loud the song was, from its beginning to its end: bass, voices, treble.",
            Playhead::Mercury => "The Play button's metal, drawn into a thread. The beat sends a ripple back along it.",
        }
    }

    /// Whether it shows how loud the song was before now. The others only show what sounds.
    pub fn remembers(self) -> bool {
        matches!(self, Playhead::Sand | Playhead::Ridge)
    }
}

choices! {
    /// The stretch Spotify ranks the listener's artists and songs over.
    Range { #[default] Weeks => "4 weeks", Months => "6 months", Year => "About a year" }
}

/// The stretch of Tint's own count that Stats shows, by the name the Mac app
/// saves it under.
mod period {
    use serde::{Deserialize, Deserializer, Serializer};
    use tint_history::Period;

    pub fn serialize<S: Serializer>(period: &Period, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(period.key())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Period, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(value.as_str().and_then(Period::from_key).unwrap_or(Period::Week))
    }
}

choices! {
    /// Starting points for the live background: general ones by intensity,
    /// genre ones by what carries the music. Custom is whatever was tuned by hand.
    Preset {
        Custom => "Custom",
        Subtle => "Subtle",
        #[default]
        Balanced => "Balanced",
        Intense => "Intense",
        Club => "Club",
        HipHop => "Hip-hop",
        Rock => "Rock",
        Chill => "Chill",
        Acoustic => "Acoustic",
        Rainy => "Rainy",
    }
}

/// Every knob a preset sets.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    pub reactivity: f32,
    pub speed: f32,
    pub glow: f32,
    pub vividness: f32,
    /// How hard kicks move the light.
    pub punch: f32,
    pub beams: u8,
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning { reactivity: 1.0, speed: 1.0, glow: 1.0, vividness: 1.0, punch: 1.0, beams: 6 }
    }
}

impl Tuning {
    pub const REACTIVITY: RangeInclusive<f32> = 0.0..=2.0;
    pub const SPEED: RangeInclusive<f32> = 0.25..=2.0;
    pub const GLOW: RangeInclusive<f32> = 0.0..=2.0;
    pub const VIVIDNESS: RangeInclusive<f32> = 0.5..=1.5;
    pub const PUNCH: RangeInclusive<f32> = 0.0..=2.0;
    pub const BEAMS: RangeInclusive<u8> = 4..=8;

    fn held(self) -> Tuning {
        Tuning {
            reactivity: held(self.reactivity, Self::REACTIVITY, 1.0),
            speed: held(self.speed, Self::SPEED, 1.0),
            glow: held(self.glow, Self::GLOW, 1.0),
            vividness: held(self.vividness, Self::VIVIDNESS, 1.0),
            punch: held(self.punch, Self::PUNCH, 1.0),
            beams: self.beams.clamp(*Self::BEAMS.start(), *Self::BEAMS.end()),
        }
    }
}

/// The value inside its range, or `fallback` for one that is no number.
fn held(value: f32, range: RangeInclusive<f32>, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(*range.start(), *range.end()) } else { fallback }
}

/// A background and the knobs it is played with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playing {
    #[serde(deserialize_with = "known")]
    pub kind: Backdrop,
    pub tuning: Tuning,
}

impl Playing {
    fn held(self) -> Playing {
        Playing { tuning: self.tuning.held(), ..self }
    }
}

/// What moves behind the window's glass.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Background {
    pub now: Playing,
    #[serde(deserialize_with = "known")]
    pub preset: Preset,
    /// The look last tuned by hand, so Custom always brings it back.
    pub custom: Option<Playing>,
    /// Picks a preset for each song, from its artist's genres and its sound.
    pub automatic: bool,
    /// Opt-in: flashes with the beat, never more than three a second.
    pub strobe: bool,
    /// How soft the light is: 1 as each kind is designed, 0 its clearest.
    pub blur: f32,
    /// How large Chladni's figures are.
    pub figures: f32,
    /// Chladni follows the plate's own tones, not the song's.
    pub physical: bool,
    /// Chladni's plate is bowed off its centre.
    pub off_center: bool,
    /// The train goes by at night, and not in the evening.
    pub night: bool,
}

impl Default for Background {
    fn default() -> Background {
        Background {
            now: Playing::default(),
            preset: Preset::Balanced,
            custom: None,
            automatic: false,
            strobe: false,
            blur: 1.0,
            figures: 1.0,
            physical: false,
            off_center: false,
            night: false,
        }
    }
}

impl Preset {
    pub const GENERAL: [Preset; 3] = [Preset::Subtle, Preset::Balanced, Preset::Intense];
    pub const GENRES: [Preset; 6] = [Preset::Club, Preset::HipHop, Preset::Rock, Preset::Chill, Preset::Acoustic, Preset::Rainy];

    /// None for Custom, which is whatever was last tuned.
    pub fn playing(self) -> Option<Playing> {
        let play = |kind, [reactivity, speed, glow, vividness, punch]: [f32; 5], beams| {
            Some(Playing { kind, tuning: Tuning { reactivity, speed, glow, vividness, punch, beams } })
        };
        match self {
            Preset::Custom => None,
            Preset::Subtle => play(Backdrop::Fluid, [0.6, 0.6, 0.6, 0.85, 0.4], 6),
            // Everything at its natural strength, on this interface's own background.
            Preset::Balanced => Some(Playing::default()),
            Preset::Intense => play(Backdrop::Beams, [1.4, 1.3, 1.3, 1.25, 1.8], 8),
            Preset::Club => play(Backdrop::Beams, [1.3, 1.0, 1.3, 1.2, 1.6], 8),
            Preset::HipHop => play(Backdrop::Beams, [1.2, 0.5, 1.2, 1.1, 2.0], 6),
            Preset::Rock => play(Backdrop::Beams, [1.1, 1.0, 1.2, 1.1, 1.3], 4),
            Preset::Chill => play(Backdrop::Fluid, [0.85, 0.45, 1.0, 1.05, 0.6], 6),
            Preset::Acoustic => play(Backdrop::Fluid, [0.75, 0.35, 0.8, 0.9, 0.3], 6),
            Preset::Rainy => play(Backdrop::Car, [0.9, 0.8, 0.9, 0.95, 0.8], 6),
        }
    }
}

impl Background {
    pub const BLUR: RangeInclusive<f32> = 0.0..=2.0;
    pub const FIGURES: RangeInclusive<f32> = 0.75..=2.0;

    /// A preset chosen by hand, which ends the automatic one.
    pub fn choose(&mut self, preset: Preset) {
        self.automatic = false;
        self.apply(preset);
    }

    /// The automatic preset's choice for a song.
    pub fn apply(&mut self, preset: Preset) {
        if self.preset == preset {
            return;
        }
        self.now = preset.playing().or(self.custom).unwrap_or(self.now);
        self.preset = preset;
    }

    /// The look the listener once chose for the song that is on, with its knobs if
    /// it was `tuned`. Those aren't what Custom brings back, unless they were tuned last.
    pub(crate) fn wear(&mut self, preset: Preset, tuned: Option<Playing>) {
        match tuned {
            Some(look) => (self.preset, self.now) = (preset, look.held()),
            None => self.apply(preset),
        }
    }

    /// A kind chosen by hand. The one a picked look has already leaves it as it is,
    /// except that no song changes it from here on.
    pub fn show(&mut self, kind: Backdrop) {
        self.tune(|look| look.kind = kind);
        self.automatic = false;
    }

    /// Changes the look by hand: it is the listener's own from here on, and no
    /// song changes it behind their back.
    pub fn tune(&mut self, change: impl FnOnce(&mut Playing)) {
        let before = self.now;
        change(&mut self.now);
        if self.now != before {
            self.automatic = false;
            self.preset = Preset::Custom;
            self.custom = Some(self.now);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Visualizer {
    pub shown: bool,
    #[serde(deserialize_with = "known")]
    pub style: Style,
    #[serde(deserialize_with = "known")]
    pub shape: Shape,
    pub sensitivity: f32,
}

impl Visualizer {
    pub const SENSITIVITY: RangeInclusive<f32> = 0.25..=3.0;
}

impl Default for Visualizer {
    fn default() -> Visualizer {
        Visualizer { shown: true, style: Style::Circular, shape: Shape::Rays, sensitivity: 1.2 }
    }
}

choices! {
    /// Ready-made equalizer curves. They, the bands and the effects are Rustify's
    /// (https://github.com/Davidonchik/rustify), under its MIT licence, in THIRD_PARTY_LICENSES.md.
    /// His Piano is not among them: it is his Jazz to the last decibel, and one of the two would
    /// always show as the other.
    Curve {
        #[default]
        Flat => "Flat",
        Acoustic => "Acoustic",
        BassBoost => "Bass boost",
        BassReducer => "Bass reducer",
        Classical => "Classical",
        Dance => "Dance",
        Deep => "Deep",
        Electronic => "Electronic",
        HipHop => "Hip-hop",
        Jazz => "Jazz",
        Latin => "Latin",
        Loudness => "Loudness",
        Lounge => "Lounge",
        Pop => "Pop",
        RnB => "R&B",
        Rock => "Rock",
        SmallSpeakers => "Small speakers",
        SpokenWord => "Spoken word",
        TrebleBoost => "Treble boost",
        TrebleReducer => "Treble reducer",
        Vocal => "Vocal",
    }
}

impl Curve {
    /// Its gains in the six bands of Basic.
    fn gains(self) -> [f32; Tone::BASIC.len()] {
        match self {
            Curve::Flat => [0.0; 6],
            Curve::Acoustic => [4.0, 3.0, 1.0, 1.5, 2.5, 2.0],
            Curve::BassBoost => [5.0, 4.0, 3.0, 1.0, 0.0, 0.0],
            Curve::BassReducer => [-3.0, -3.0, -1.0, 0.0, 0.0, 0.0],
            Curve::Classical => [4.0, 3.0, 0.0, 0.0, 0.0, 3.0],
            Curve::Dance => [5.0, 3.0, 0.0, 1.0, 3.0, 4.0],
            Curve::Deep => [4.0, 2.0, 0.0, 1.0, 3.0, 2.0],
            Curve::Electronic => [4.0, 2.0, 0.0, 0.0, 3.0, 5.0],
            Curve::HipHop => [5.0, 3.0, 0.0, 1.0, 2.0, 1.0],
            Curve::Jazz => [3.0, 1.0, 0.0, 1.0, 2.0, 3.0],
            Curve::Latin => [3.0, 0.0, 0.0, 1.0, 3.0, 4.0],
            Curve::Loudness => [5.0, 3.0, 0.0, 0.0, 3.0, 4.0],
            Curve::Lounge => [3.0, 0.0, 0.0, 0.0, 2.0, 3.0],
            Curve::Pop => [-1.0, -1.0, 2.0, 3.0, 2.0, 0.0],
            Curve::RnB => [4.0, 2.0, 0.0, 1.0, 2.0, 1.0],
            Curve::Rock => [4.0, 2.0, 0.0, 1.0, 3.0, 4.0],
            Curve::SmallSpeakers => [4.0, 2.0, 0.0, -1.0, -2.0, -2.0],
            Curve::SpokenWord => [-2.0, -1.0, 0.0, 2.0, 3.0, 1.0],
            Curve::TrebleBoost => [0.0, 0.0, 0.0, 1.0, 3.0, 5.0],
            Curve::TrebleReducer => [0.0, 0.0, 0.0, -2.0, -3.0, -3.0],
            Curve::Vocal => [-1.0, -2.0, 0.0, 3.0, 3.0, 2.0],
        }
    }

    /// All of what it sets: nothing in the bands that only Pro has, and the level left to Tint.
    pub fn tone(self, pro: bool) -> Tone {
        let mut tone = Tone { pro, ..Tone::default() };
        for (band, gain) in Tone::BASIC.into_iter().zip(self.gains()) {
            tone.gains[band] = gain;
        }
        tone
    }
}

choices! {
    /// What the equalizer can do to the sound besides its bands.
    Effect {
        #[default]
        None => "No effect",
        Underwater => "Underwater",
        UnderwaterWave => "Underwater wave",
        LoFi => "Lo-fi",
        Telephone => "Telephone",
        Echo => "Echo",
        Chorus => "Chorus",
        Reverb => "Reverb",
    }
}

impl Effect {
    /// How it sounds, in a line beside its name.
    pub fn about(self) -> &'static str {
        match self {
            Effect::None => "One can go on top of the bands",
            Effect::Underwater => "Muffled and deep, as heard from under water",
            Effect::UnderwaterWave => "The same, drifting slowly to and fro",
            Effect::LoFi => "Narrow and crunchy, like an old sampler",
            Effect::Telephone => "Thin and pushed too hard, like a phone call",
            Effect::Echo => "Every sound comes back, softer each time",
            Effect::Chorus => "Shimmers, as if two played the same",
            Effect::Reverb => "A long tail, as in a cavern",
        }
    }
}

/// What the equalizer's bands do: a gain in decibels each, and the level that goes with them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tone {
    /// Those only Pro has keep their place while it is off.
    pub gains: [f32; Tone::BANDS.len()],
    /// All twelve bands, and not the six of Basic.
    pub pro: bool,
    /// Decibels on everything, set by hand. None leaves that to Tint (`headroom`).
    pub preamp: Option<f32>,
}

impl Tone {
    /// The bands' centres in hertz.
    pub const BANDS: [f32; 12] = [30.0, 60.0, 95.0, 150.0, 250.0, 400.0, 630.0, 1000.0, 2400.0, 4800.0, 8000.0, 15_000.0];
    /// The ones that Basic has, too.
    pub const BASIC: [usize; 6] = [1, 3, 5, 7, 8, 11];
    pub const GAIN: RangeInclusive<f32> = -6.0..=6.0;
    pub const PREAMP: RangeInclusive<f32> = -18.0..=6.0;
    /// What everything here is set in steps of.
    pub const STEP: f32 = 0.5;
    /// How narrow a band is: a little over an octave.
    pub const Q: f64 = 1.15;
    /// The share of the rate that a band's centre stays under.
    pub const HIGHEST: f32 = 0.45;

    /// The bands there are to set, by their place among all twelve.
    pub fn bands(&self) -> &'static [usize] {
        const ALL: [usize; Tone::BANDS.len()] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        if self.pro { &ALL } else { &Self::BASIC }
    }

    /// The gains the sound gets: a band that isn't there to set does nothing.
    pub fn heard(&self) -> [f32; Tone::BANDS.len()] {
        std::array::from_fn(|band| if self.pro || Self::BASIC.contains(&band) { self.gains[band] } else { 0.0 })
    }

    pub fn set(&mut self, band: usize, gain: f32) {
        if let Some(held) = self.gains.get_mut(band) {
            *held = step(gain, Self::GAIN);
        }
    }

    /// The preamp set by hand.
    pub fn trim(&mut self, preamp: f32) {
        self.preamp = Some(step(preamp, Self::PREAMP));
    }

    /// The bands' gain in decibels at any frequency, for a sound of this rate.
    pub fn sweep(&self, rate: f32) -> impl Fn(f32) -> f32 + use<> {
        peaks(Self::BANDS.into_iter().zip(self.heard()), Self::Q, rate)
    }

    /// The gain put on everything so that no frequency leaves louder than it came in: a song
    /// mastered to full scale has no room for a boost, so boosts are had by turning the rest
    /// down. Bands beside each other add up, so the loudest of them alone doesn't tell.
    pub fn headroom(&self, rate: f32) -> f32 {
        if self.heard().iter().all(|gain| *gain <= 0.0) {
            return 0.0;
        }
        let (sweep, reach) = (self.sweep(rate), rate * 0.49 / 15.0);
        let peak = (0..=512).map(|part| sweep(15.0 * reach.powf(part as f32 / 512.0))).fold(0.0, f32::max);
        0.0 - (peak * 10.0).ceil() / 10.0
    }

    /// The gain on everything, whoever chose it.
    pub fn level(&self, rate: f32) -> f32 {
        self.preamp.unwrap_or_else(|| self.headroom(rate))
    }

    fn held(self) -> Tone {
        Tone {
            gains: self.gains.map(|gain| held(gain, Self::GAIN, 0.0)),
            preamp: self.preamp.map(|preamp| held(preamp, Self::PREAMP, 0.0)),
            ..self
        }
    }

    /// What Tint's ten bands did before it had these: an octave wide each, and twelve decibels
    /// either way. A curve that was ready-made is the one of that name now. One made by hand is
    /// taken over by ear, so to say: these bands are set until together they do what it did at
    /// each of their centres, as far as they reach.
    fn from_octaves(gains: [f32; 10]) -> Tone {
        const OCTAVES: [f32; 10] = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0];
        const READY: [(Curve, [f32; 10]); 10] = [
            (Curve::Flat, [0.0; 10]),
            (Curve::BassBoost, [6.0, 5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            (Curve::BassReducer, [-6.0, -5.0, -4.0, -2.5, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            (Curve::TrebleBoost, [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 6.0]),
            (Curve::Vocal, [-2.0, -3.0, -3.0, 1.0, 3.5, 4.0, 3.0, 1.5, 0.0, -1.5]),
            (Curve::Rock, [5.0, 4.0, 3.0, 1.5, -0.5, -1.0, 0.5, 2.5, 3.5, 4.5]),
            (Curve::Electronic, [4.5, 4.0, 1.0, 0.0, -2.0, 2.0, 1.0, 1.5, 4.0, 5.0]),
            (Curve::HipHop, [5.0, 4.5, 1.5, 3.0, -1.0, -1.0, 1.5, -0.5, 2.0, 3.0]),
            (Curve::Acoustic, [4.0, 4.0, 3.0, 1.0, 2.0, 2.0, 3.0, 3.5, 3.0, 2.0]),
            (Curve::SmallSpeakers, [0.0, 3.0, 5.0, 4.0, 2.0, 0.0, -1.0, -1.5, -2.0, -2.5]),
        ];
        if let Some((curve, _)) = READY.iter().find(|(_, ready)| *ready == gains) {
            return curve.tone(false);
        }
        const RATE: f32 = 48_000.0;
        let before = peaks(OCTAVES.into_iter().zip(gains), std::f64::consts::SQRT_2, RATE);
        let mut tone = Tone { pro: true, ..Tone::default() };
        // What one band takes up its neighbours have too much of, so it goes round until it settles.
        for _ in 0..40 {
            for (band, centre) in Self::BANDS.into_iter().enumerate() {
                let missing = before(centre) - tone.sweep(RATE)(centre);
                tone.gains[band] = held(tone.gains[band] + missing, Self::GAIN, 0.0);
            }
        }
        tone.gains = tone.gains.map(|gain| step(gain, Self::GAIN));
        tone
    }
}

/// The nearest step inside the range.
fn step(value: f32, range: RangeInclusive<f32>) -> f32 {
    held((value / Tone::STEP).round() * Tone::STEP, range, 0.0)
}

/// The gain in decibels, at any frequency, of peaking filters one after another: a centre in
/// hertz and a gain each. By the standard formulas (Bristow-Johnson's), which the host plays by.
/// One the rate can't carry does nothing. In doubles: at a low frequency and a high rate the
/// terms nearly cancel.
fn peaks(bands: impl IntoIterator<Item = (f32, f32)>, q: f64, rate: f32) -> impl Fn(f32) -> f32 {
    let turn = std::f64::consts::TAU / f64::from(rate);
    let shape = |(centre, gain): (f32, f32)| {
        let (sine, cosine) = (turn * f64::from(centre.min(rate * Tone::HIGHEST))).sin_cos();
        (cosine, (sine / (2.0 * q)).powi(2), 10f64.powf(f64::from(gain) / 20.0))
    };
    let bands: Vec<_> = bands.into_iter().filter(|(centre, gain)| *gain != 0.0 && *centre < rate / 2.0).map(shape).collect();
    move |frequency| {
        let (sine, cosine) = (turn * f64::from(frequency)).sin_cos();
        let through = |(centre, width, gain): &(f64, f64, f64)| {
            let (away, near) = ((cosine - centre).powi(2), sine * sine * width);
            (away + near * gain) / (away + near / gain)
        };
        (10.0 * bands.iter().map(through).product::<f64>().log10()) as f32
    }
}

/// All that the sound is put through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    pub on: bool,
    pub tone: Tone,
    #[serde(deserialize_with = "known")]
    pub effect: Effect,
}

impl Voice {
    /// Something is heard of it. The player's sound is taken over for nothing less.
    pub fn shapes(&self) -> bool {
        let Voice { on, tone, effect } = self;
        *on && (*effect != Effect::None || tone.preamp.is_some_and(|preamp| preamp != 0.0) || tone.heard() != [0.0; Tone::BANDS.len()])
    }
}

/// A preset of the listener's own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub name: String,
    pub tone: Tone,
}

/// What one of the computer's outputs was left with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Left {
    pub output: String,
    pub voice: Voice,
}

/// The equalizer: what it does now, the listener's own presets, and what each of the
/// computer's outputs is to sound like. Headphones and speakers seldom want the same.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub on: bool,
    pub tone: Tone,
    #[serde(deserialize_with = "known")]
    pub effect: Effect,
    /// The song moves behind the bands.
    pub spectrum: bool,
    /// By name.
    pub saved: Vec<Saved>,
    /// The output all of this is for, by a name of the system's. None until a song has played here.
    pub output: Option<String>,
    /// The others, the one that was left last at the end.
    pub outputs: Vec<Left>,
    /// The ten bands of a Tint before this one (`Tone::from_octaves`), and so only ever read.
    #[serde(rename = "gains", skip_serializing)]
    octaves: Option<Vec<f32>>,
}

impl Default for Equalizer {
    fn default() -> Equalizer {
        Equalizer {
            on: false,
            tone: Tone::default(),
            effect: Effect::None,
            spectrum: true,
            saved: Vec::new(),
            output: None,
            outputs: Vec::new(),
            octaves: None,
        }
    }
}

impl Equalizer {
    /// How many letters a preset's name may have.
    pub const NAME: usize = 24;
    /// How many outputs are remembered besides the one in use.
    const OUTPUTS: usize = 24;

    pub fn voice(&self) -> Voice {
        Voice { on: self.on, tone: self.tone, effect: self.effect }
    }

    /// The listener's own preset that is set, by its place among them. None once anything in it
    /// was moved by hand.
    pub fn own(&self) -> Option<usize> {
        self.saved.iter().position(|saved| (saved.tone.heard(), saved.tone.preamp) == (self.tone.heard(), self.tone.preamp))
    }

    /// The ready-made curve that is set.
    pub fn curve(&self) -> Option<Curve> {
        let heard = self.tone.heard();
        Curve::ALL.iter().copied().find(|curve| self.tone.preamp.is_none() && curve.tone(self.tone.pro).heard() == heard)
    }

    /// The listener's own preset of this name, whatever its letters' case.
    pub fn named(&self, name: &str) -> Option<usize> {
        let name = name.trim().to_lowercase();
        self.saved.iter().position(|saved| saved.name.to_lowercase() == name)
    }

    /// Keeps what is set under a name, in the place of what had it before.
    pub fn save(&mut self, name: &str) {
        let saved = Saved { name: name.trim().to_owned(), tone: self.tone };
        match self.named(name) {
            Some(at) => self.saved[at] = saved,
            None => self.saved.push(saved),
        }
        self.saved.sort_by_key(|saved| saved.name.to_lowercase());
    }

    /// The sound goes to this output from now on. What was set stays with the one it left. The one
    /// it comes to has what that was left with, and one that is new begins with what was set.
    pub fn go_to(&mut self, output: &str) {
        if self.output.as_deref() == Some(output) {
            return;
        }
        let back = self.outputs.iter().position(|left| left.output == output).map(|at| self.outputs.remove(at).voice);
        if let Some(left) = self.output.replace(output.to_owned()) {
            self.outputs.push(Left { output: left, voice: self.voice() });
            self.outputs.drain(..self.outputs.len().saturating_sub(Self::OUTPUTS));
        }
        if let Some(Voice { on, tone, effect }) = back {
            (self.on, self.tone, self.effect) = (on, tone, effect);
        }
    }

    fn held(mut self) -> Equalizer {
        if let Some(octaves) = self.octaves.take().and_then(|octaves| octaves.try_into().ok()) {
            self.tone = Tone::from_octaves(octaves);
        }
        self.tone = self.tone.held();
        self.saved.iter_mut().for_each(|saved| saved.tone = saved.tone.held());
        self.outputs.iter_mut().for_each(|left| left.voice.tone = left.voice.tone.held());
        self
    }
}

/// What lights up or moves under the pointer, each thing by itself. What is off has the plain plate that it has
/// with motion off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pointer {
    pub tiles: bool,
    pub songs: bool,
    pub sidebar: bool,
    pub covers: bool,
    /// The ring round the disc, and the light on its rim.
    pub ring: bool,
    pub stats: bool,
}

impl Default for Pointer {
    fn default() -> Pointer {
        Pointer { tiles: true, songs: true, sidebar: true, covers: true, ring: true, stats: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "known")]
    pub language: Language,
    #[serde(deserialize_with = "known")]
    pub size: Size,
    pub accent_from_cover: bool,
    #[serde(deserialize_with = "known")]
    pub accent: Accent,
    /// The keyboard's lights take a colour from the playing cover, on a computer that lets them be changed.
    pub light_keyboard: bool,
    /// What the interface's round faces are cast in.
    #[serde(deserialize_with = "known")]
    pub metal: Metal,
    /// How much the panels' glass hides.
    pub glass: f32,
    pub reduce_motion: bool,
    pub pointer: Pointer,
    /// The window is looked at while another program is in front, as on a second monitor: nothing in it
    /// stops for that.
    pub second_monitor: bool,
    /// YouTube Music's site stands in Tint as the site draws it, and not in Tint's look.
    pub youtube_original: bool,
    /// The listener has said which of the two it shall be, and isn't asked again.
    pub youtube_look_asked: bool,
    pub background: Background,
    pub visualizer: Visualizer,
    #[serde(deserialize_with = "known")]
    pub cover: CoverShape,
    /// Off, the card holds one turn. The disc never moves.
    pub cover_motion: bool,
    #[serde(deserialize_with = "known")]
    pub playhead: Playhead,
    /// What is behind the heading of a playlist, an album or an artist.
    pub heading: Heading,
    /// Now Playing shows the lyrics beside the player.
    pub split_lyrics: bool,
    /// What the words of a song are set in.
    #[serde(deserialize_with = "known")]
    pub face: Face,
    pub equalizer: Equalizer,
    /// 0 to 1, for playback on this computer.
    pub volume: f32,
    /// Songs play on this computer, through Soloist, from the moment Tint opens.
    pub plays_here: bool,
    /// Home offers to play on this computer: until it does, or until the listener has put that away.
    pub offers_here: bool,
    /// Where the listener said Soloist is, when it isn't where Tint looks.
    pub soloist: Option<String>,
    /// The Spotify developer app the library signs in through. Public: PKCE has no secret.
    pub client_id: Option<String>,
    /// What the two halves of Stats were last looked at over.
    #[serde(with = "period")]
    pub stats_period: Period,
    #[serde(deserialize_with = "known")]
    pub stats_range: Range,
    /// An artist's releases are shown as covers alone, without their songs.
    pub releases_as_covers: bool,
    /// The sidebar is a strip of covers.
    pub sidebar_folded: bool,
    #[serde(deserialize_with = "known")]
    pub shelving: Shelving,
    /// Which of Tint's defaults this was kept with (`DEFAULTS`), none in a file from before they were
    /// counted. A file has every setting in it, also those nobody touched.
    #[serde(default)]
    pub defaults: u8,
}

impl Settings {
    /// Goes up when a default changes that is to reach those who have a file already (`held`).
    const DEFAULTS: u8 = 1;

    /// `AppSettings.glassOpacityRange`.
    pub const GLASS: RangeInclusive<f32> = 0.2..=0.9;

    /// The Mac ships 0.62. On a laptop's panel under Windows the live background
    /// then shows only round the panes.
    pub const DEFAULT_GLASS: f32 = if cfg!(windows) { 0.4 } else { 0.62 };

    /// Every number inside its range, for settings that came from a file, and today's defaults in the
    /// place of older ones.
    pub fn held(mut self) -> Settings {
        if self.defaults == 0 {
            // The accent was a fixed blue, and lyrics were in Modern. A listener who has those was given
            // them: whoever picked an accent has another, and it stays.
            self.accent_from_cover |= self.accent == Accent::Blue;
            if self.face == Face::Modern {
                self.face = Face::default();
            }
        }
        self.defaults = Self::DEFAULTS;
        self.glass = held(self.glass, Self::GLASS, Self::DEFAULT_GLASS);
        self.volume = held(self.volume, 0.0..=1.0, 0.7);
        self.visualizer.sensitivity = held(self.visualizer.sensitivity, Visualizer::SENSITIVITY, 1.2);
        self.background.now = self.background.now.held();
        self.background.custom = self.background.custom.map(Playing::held);
        self.background.blur = held(self.background.blur, Background::BLUR, 1.0);
        self.background.figures = held(self.background.figures, Background::FIGURES, 1.0);
        self.heading = self.heading.held();
        self.equalizer = self.equalizer.held();
        self
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            language: Language::System,
            size: Size::Standard,
            accent_from_cover: true,
            accent: Accent::Blue,
            light_keyboard: false,
            metal: Metal::Chrome,
            glass: Self::DEFAULT_GLASS,
            reduce_motion: false,
            pointer: Pointer::default(),
            second_monitor: false,
            // Whose account it is decides: YouTube's terms don't foresee another look (`plans/rune-migration.md`).
            youtube_original: true,
            youtube_look_asked: false,
            background: Background::default(),
            visualizer: Visualizer::default(),
            cover: CoverShape::Disc,
            cover_motion: true,
            playhead: Playhead::Dots,
            heading: Heading::default(),
            split_lyrics: true,
            face: Face::default(),
            equalizer: Equalizer::default(),
            volume: 0.7,
            plays_here: false,
            offers_here: true,
            soloist: None,
            client_id: None,
            stats_period: Period::Week,
            stats_range: Range::Weeks,
            releases_as_covers: false,
            sidebar_folded: false,
            shelving: Shelving::Recents,
            defaults: Self::DEFAULTS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_they_were_kept() {
        let mut settings = Settings { language: Language::Ukrainian, size: Size::Large, accent: Accent::Amber, metal: Metal::Gunmetal, plays_here: true, ..Settings::default() };
        settings.background.tune(|look| {
            look.kind = Backdrop::Car;
            look.tuning.speed = 0.5;
        });
        (settings.visualizer.shape, settings.playhead) = (Shape::Wave, Playhead::Mercury);
        settings.heading.behind = Behind::Strings;
        settings.heading.turn(1, 0.7);
        settings.equalizer.effect = Effect::UnderwaterWave;
        settings.equalizer.tone = Curve::Rock.tone(true);
        settings.equalizer.save("Rock, but mine");
        settings.equalizer.go_to("headphones");
        settings.equalizer.go_to("speakers");
        settings.equalizer.tone.set(3, -4.5);
        settings.equalizer.tone.trim(-3.0);
        (settings.stats_period, settings.stats_range) = (Period::Month, Range::Year);
        (settings.sidebar_folded, settings.shelving) = (true, Shelving::Creator);
        (settings.pointer.covers, settings.pointer.ring) = (false, false);
        let kept = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&kept).unwrap().held(), settings);
        // Names, not numbers: a choice added in the middle must not move the ones after it.
        assert!(kept.contains(r#""language":"ukrainian""#) && kept.contains(r#""kind":"car""#), "{kept}");
    }

    #[test]
    fn a_file_from_another_version_opens_with_defaults_for_what_it_lacks_or_misnames() {
        let settings: Settings =
            serde_json::from_str(r#"{"size":"enormous","glass":7,"background":{"now":{"kind":"volcano"}},"metal":"gold","playhead":"wave","stats_period":"decade","unheard_of":1}"#).unwrap();
        let settings = settings.held();
        assert_eq!((settings.size, settings.glass, settings.background.now.kind), (Size::Standard, 0.9, Backdrop::Mercury));
        // There was gold once, and rose.
        assert_eq!((settings.metal, settings.playhead, settings.stats_period), (Metal::Chrome, Playhead::Dots, Period::Week));
        assert_eq!(settings.visualizer, Visualizer::default());
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().held(), Settings::default());
        // A drive along a highway has become a ride on a train, and the rain on a window is seen from a car.
        for (before, now) in [("highway", Backdrop::Train), ("rain", Backdrop::Car)] {
            let settings: Settings = serde_json::from_str(&format!(r#"{{"background":{{"now":{{"kind":"{before}"}}}}}}"#)).unwrap();
            assert_eq!(settings.held().background.now.kind, now);
        }
    }

    #[test]
    fn a_file_kept_with_older_defaults_gets_todays_and_keeps_what_was_chosen() {
        let open = |file: &str| serde_json::from_str::<Settings>(file).unwrap().held();
        let given = open(r#"{"accent_from_cover":false,"accent":"blue","face":"modern"}"#);
        assert_eq!((given.accent_from_cover, given.face), (true, Face::Rounded));
        let chosen = open(r#"{"accent_from_cover":false,"accent":"violet","face":"serif"}"#);
        assert_eq!((chosen.accent_from_cover, chosen.accent, chosen.face), (false, Accent::Violet, Face::Serif));
        // It happens once: who goes back to what was the default finds it there the next time.
        let back = Settings { accent_from_cover: false, face: Face::Modern, ..given };
        assert_eq!(open(&serde_json::to_string(&back).unwrap()), back);
    }

    #[test]
    fn a_preset_brings_its_whole_look_and_custom_brings_the_tuned_one_back() {
        let mut background = Background::default();
        background.tune(|look| look.kind = Backdrop::Car);
        assert_eq!(background.preset, Preset::Custom);
        background.choose(Preset::Intense);
        assert_eq!((background.now.kind, background.now.tuning.beams), (Backdrop::Beams, 8));
        background.choose(Preset::Club);
        background.choose(Preset::Custom);
        assert_eq!(background.now, Playing { kind: Backdrop::Car, ..Playing::default() });
    }

    #[test]
    fn the_look_tuned_by_hand_is_still_there_after_a_start_with_a_songs_own_on_show() {
        let mut settings = Settings::default();
        settings.background.tune(|look| look.kind = Backdrop::Car);
        // What a song has of its own, and then the automatic preset is turned off while it plays.
        settings.background.wear(Preset::Custom, Some(Playing { kind: Backdrop::Beams, ..Playing::default() }));
        settings.background.automatic = false;
        let mut opened = settings.clone().held().background;
        assert_eq!(opened, settings.background);
        opened.choose(Preset::Club);
        opened.choose(Preset::Custom);
        assert_eq!(opened.now.kind, Backdrop::Car);
    }

    #[test]
    fn touching_a_knob_by_hand_ends_the_automatic_preset_and_a_knob_put_where_it_was_does_not() {
        let mut background = Background { automatic: true, ..Background::default() };
        background.apply(Preset::Rock);
        assert!(background.automatic);
        background.tune(|look| look.tuning.beams = 4);
        assert_eq!((background.automatic, background.preset), (true, Preset::Rock));
        background.tune(|look| look.tuning.beams = 5);
        assert_eq!((background.automatic, background.preset), (false, Preset::Custom));
        // A kind is chosen, whichever is on.
        let mut picked = Background { automatic: true, ..Background::default() };
        picked.apply(Preset::Rock);
        picked.show(Backdrop::Beams);
        assert_eq!((picked.automatic, picked.preset), (false, Preset::Rock));
        picked.show(Backdrop::Car);
        assert_eq!((picked.preset, picked.now.kind), (Preset::Custom, Backdrop::Car));
    }

    #[test]
    fn a_band_moved_by_hand_leaves_its_curve_and_no_boost_can_clip() {
        let mut equalizer = Equalizer { on: true, tone: Curve::BassBoost.tone(false), ..Equalizer::default() };
        assert_eq!(equalizer.curve(), Some(Curve::BassBoost));
        let tone = equalizer.tone;
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            // Each band is its own gain at its centre and a little of its neighbours'.
            let bass = tone.sweep(rate)(60.0);
            assert!((5.0..6.5).contains(&bass), "{bass} dB at {rate}");
            let headroom = tone.headroom(rate);
            assert!((-7.0..=-5.5).contains(&headroom), "{headroom} dB at {rate}");
            let sweep = tone.sweep(rate);
            assert!((20..20_000).step_by(7).all(|tone| sweep(tone as f32) + headroom <= 0.0));
        }
        equalizer.tone.set(11, 40.0);
        assert_eq!((equalizer.curve(), equalizer.tone.gains[11]), (None, 6.0));
        equalizer.tone.set(11, 0.2);
        assert_eq!((equalizer.curve(), equalizer.tone.gains[11]), (Some(Curve::BassBoost), 0.0));
        assert_eq!(Tone::default().headroom(44_100.0), 0.0);
        assert_eq!(Curve::BassReducer.tone(false).headroom(44_100.0), 0.0, "a cut needs no room");
        // Rustify's own numbers for a curve of his: neighbours add up to more than any of them.
        let mut his = Tone::default();
        for (band, gain) in Tone::BASIC.into_iter().zip([1.0, 4.5, 4.5, 2.0, 0.5, 0.0]) {
            his.set(band, gain);
        }
        assert!((-5.6..=-5.4).contains(&his.headroom(48_000.0)), "{}", his.headroom(48_000.0));
    }

    #[test]
    fn the_bands_only_pro_has_keep_their_place_and_do_nothing_without_it() {
        let mut equalizer = Equalizer { on: true, tone: Curve::Jazz.tone(true), ..Equalizer::default() };
        assert_eq!((equalizer.tone.bands().len(), equalizer.curve()), (12, Some(Curve::Jazz)));
        equalizer.tone.set(9, 4.0);
        assert_eq!(equalizer.curve(), None);
        equalizer.tone.pro = false;
        assert_eq!((equalizer.tone.bands().len(), equalizer.curve()), (6, Some(Curve::Jazz)));
        assert_eq!(equalizer.tone.sweep(48_000.0)(4800.0), Curve::Jazz.tone(false).sweep(48_000.0)(4800.0));
        equalizer.tone.pro = true;
        assert_eq!(equalizer.tone.gains[9], 4.0);
        // The level is part of what a ready-made curve is.
        equalizer.tone = Curve::Jazz.tone(true);
        equalizer.tone.trim(-20.0);
        assert_eq!((equalizer.curve(), equalizer.tone.level(48_000.0)), (None, -18.0));
    }

    #[test]
    fn only_what_can_be_heard_is_worth_taking_the_sound_over_for() {
        let on = Voice { on: true, ..Voice::default() };
        assert!(!on.shapes());
        assert!(Voice { effect: Effect::Echo, ..on }.shapes());
        assert!(!Voice { effect: Effect::Echo, on: false, ..on }.shapes());
        let mut hidden = on;
        hidden.tone.set(0, 3.0);
        assert!(!hidden.shapes(), "a band of Pro's, and Pro is off");
        hidden.tone.pro = true;
        assert!(hidden.shapes());
        let mut quiet = on;
        quiet.tone.trim(0.0);
        assert!(!quiet.shapes());
        quiet.tone.trim(-2.0);
        assert!(quiet.shapes());
    }

    #[test]
    fn a_preset_of_ones_own_is_found_by_what_it_does_and_kept_by_name() {
        let mut equalizer = Equalizer { tone: Curve::Rock.tone(false), ..Equalizer::default() };
        equalizer.save(" Car ");
        assert_eq!((equalizer.saved[0].name.as_str(), equalizer.own(), equalizer.curve()), ("Car", Some(0), Some(Curve::Rock)));
        equalizer.tone.set(1, 1.5);
        assert_eq!(equalizer.own(), None);
        equalizer.save("attic");
        assert_eq!((equalizer.own(), equalizer.named("CAR")), (Some(0), Some(1)));
        // The same name again takes the place of what had it.
        equalizer.save("CAR");
        assert_eq!((equalizer.saved.len(), equalizer.saved[1].tone), (2, equalizer.tone));
    }

    #[test]
    fn each_output_has_back_what_it_was_left_with() {
        // What was set before any output was known is for the first there is.
        let mut equalizer = Equalizer { tone: Curve::Rock.tone(false), ..Equalizer::default() };
        equalizer.go_to("speakers");
        assert_eq!((equalizer.curve(), equalizer.outputs.len()), (Some(Curve::Rock), 0));
        equalizer.go_to("headphones");
        assert_eq!(equalizer.curve(), Some(Curve::Rock), "a new one begins with what was set");
        (equalizer.on, equalizer.tone, equalizer.effect) = (true, Curve::Jazz.tone(true), Effect::Reverb);
        equalizer.go_to("speakers");
        assert_eq!((equalizer.on, equalizer.curve(), equalizer.effect), (false, Some(Curve::Rock), Effect::None));
        equalizer.go_to("speakers");
        equalizer.go_to("headphones");
        assert_eq!((equalizer.on, equalizer.curve(), equalizer.effect), (true, Some(Curve::Jazz), Effect::Reverb));
        assert_eq!(equalizer.outputs.len(), 1);
        // The ones that were left longest ago are forgotten first.
        for number in 0..40 {
            equalizer.go_to(&number.to_string());
        }
        assert_eq!((equalizer.outputs.len(), equalizer.outputs[0].output.as_str()), (Equalizer::OUTPUTS, "15"));
    }

    #[test]
    fn the_ten_bands_of_an_older_tint_become_these_twelve() {
        let open = |gains: &[f32]| {
            let file = format!(r#"{{"equalizer":{{"on":true,"gains":{gains:?}}}}}"#);
            serde_json::from_str::<Settings>(&file).unwrap().held().equalizer
        };
        let boost = open(&[6.0, 5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!((boost.on, boost.curve(), boost.tone.pro), (true, Some(Curve::BassBoost), false));
        assert_eq!(open(&[0.0; 10]).curve(), Some(Curve::Flat));
        // One made by hand sounds as it did, as far as six decibels reach.
        let octaves = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16_000.0];
        for by_hand in [[2.0, 3.0, 1.5, 0.0, -1.0, -2.0, -1.0, 1.0, 2.5, 3.0], [0.0, 0.0, 0.0, 4.0, 0.0, 0.0, -3.0, 0.0, 0.0, 0.0], [-3.0; 10]] {
            let before = peaks(octaves.into_iter().zip(by_hand), std::f64::consts::SQRT_2, 48_000.0);
            let tone = open(&by_hand).tone;
            assert!(tone.pro && tone.gains.iter().all(|gain| gain % 0.5 == 0.0), "{:?}", tone.gains);
            let now = tone.sweep(48_000.0);
            for part in 0..=100 {
                let frequency = 30.0 * 500f32.powf(part as f32 / 100.0);
                let (was, is) = (before(frequency), now(frequency));
                assert!((was - is).abs() < 1.6, "{by_hand:?} at {frequency:.0} Hz: {is:.1} dB, and it was {was:.1}. {:?}", tone.gains);
            }
        }
        assert!(open(&[12.0; 10]).tone.gains.iter().all(|gain| *gain <= 6.0));
        // It happens once, and a file with something else there is no reason to lose the switch.
        let kept = serde_json::to_value(Settings { equalizer: boost.clone(), ..Settings::default() }).unwrap();
        assert_eq!(kept["equalizer"].get("gains"), None);
        assert_eq!(serde_json::from_value::<Settings>(kept).unwrap().held().equalizer, boost);
        assert_eq!((open(&[1.0, 2.0]).on, open(&[1.0, 2.0]).curve()), (true, Some(Curve::Flat)));
    }

    #[test]
    fn every_choice_has_a_name() {
        assert!(Preset::ALL.iter().all(|preset| !preset.label().is_empty()));
        assert_eq!(Preset::ALL.len(), Preset::GENERAL.len() + Preset::GENRES.len() + 1);
        assert_eq!(Preset::ALL.iter().filter(|preset| preset.playing().is_none()).count(), 1);
    }
}
