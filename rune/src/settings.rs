//! What the listener has set, as plain data: the Mac app's `AppSettings` and
//! `VisualSettings` in one, with its ranges and most of its defaults.
//!
//! Views change it in place and read it back; whoever hosts the window sees that
//! it changed and keeps it. A file from another version always opens: a field it
//! lacks, or holds something strange in, takes its default.

use crate::backdrop::Backdrop;
use crate::faces::Face;
use crate::fx::Metal;
use crate::mix::Recipe;
use crate::theme::Scale;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::ops::RangeInclusive;
use tint_history::Period;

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
    /// How large the window draws its type, spacing and artwork.
    Size { Compact => "Compact", #[default] Standard => "Standard", Large => "Large" }
}

impl Size {
    /// Windows already makes a point as large as the Mac's Standard one, so
    /// there Standard is the Mac's Compact.
    pub fn scale(self) -> Scale {
        match (self, cfg!(windows)) {
            (Size::Compact, true) => Scale::SMALL,
            (Size::Compact, false) | (Size::Standard, true) => Scale::COMPACT,
            (Size::Standard, false) | (Size::Large, true) => Scale::STANDARD,
            (Size::Large, false) => Scale::LARGE,
        }
    }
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
            Preset::Rainy => play(Backdrop::Rain, [0.9, 0.8, 0.9, 0.95, 0.8], 6),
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
    /// Ready-made equalizer curves.
    Curve {
        #[default]
        Flat => "Flat",
        BassBoost => "Bass boost",
        BassReducer => "Bass reducer",
        TrebleBoost => "Treble boost",
        Vocal => "Vocal",
        Rock => "Rock",
        Electronic => "Electronic",
        HipHop => "Hip-hop",
        Acoustic => "Acoustic",
        SmallSpeakers => "Small speakers",
    }
}

impl Curve {
    pub fn gains(self) -> [f32; Equalizer::BANDS.len()] {
        match self {
            Curve::Flat => [0.0; 10],
            Curve::BassBoost => [6.0, 5.0, 4.0, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            Curve::BassReducer => [-6.0, -5.0, -4.0, -2.5, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            Curve::TrebleBoost => [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 6.0],
            Curve::Vocal => [-2.0, -3.0, -3.0, 1.0, 3.5, 4.0, 3.0, 1.5, 0.0, -1.5],
            Curve::Rock => [5.0, 4.0, 3.0, 1.5, -0.5, -1.0, 0.5, 2.5, 3.5, 4.5],
            Curve::Electronic => [4.5, 4.0, 1.0, 0.0, -2.0, 2.0, 1.0, 1.5, 4.0, 5.0],
            Curve::HipHop => [5.0, 4.5, 1.5, 3.0, -1.0, -1.0, 1.5, -0.5, 2.0, 3.0],
            Curve::Acoustic => [4.0, 4.0, 3.0, 1.0, 2.0, 2.0, 3.0, 3.5, 3.0, 2.0],
            // What a laptop can't play is left alone; the low mids it can are filled in.
            Curve::SmallSpeakers => [0.0, 3.0, 5.0, 4.0, 2.0, 0.0, -1.0, -1.5, -2.0, -2.5],
        }
    }
}

/// A ten-band graphic equalizer (`Playback/Equalizer.swift`): bands an octave
/// apart and an octave wide, in decibels.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equalizer {
    pub on: bool,
    pub gains: [f32; Equalizer::BANDS.len()],
}

impl Equalizer {
    /// The bands' centres in hertz.
    pub const BANDS: [f32; 10] = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
    pub const GAIN: RangeInclusive<f32> = -12.0..=12.0;

    /// The ready-made curve the bands stand at; None once one was moved by hand.
    pub fn curve(&self) -> Option<Curve> {
        Curve::ALL.iter().copied().find(|curve| curve.gains() == self.gains)
    }

    pub fn set(&mut self, band: usize, gain: f32) {
        if let Some(held) = self.gains.get_mut(band) {
            *held = gain.clamp(*Self::GAIN.start(), *Self::GAIN.end());
        }
    }

    /// The gain in decibels at `frequency`, by the standard peaking-filter
    /// formulas (Bristow-Johnson's). In doubles: at a low frequency and a high
    /// rate the terms nearly cancel.
    pub fn response(&self, frequency: f32, rate: f32) -> f32 {
        let turns = 2.0 * std::f64::consts::PI / f64::from(rate);
        let w = turns * f64::from(frequency);
        let mut total = 0.0;
        for (centre, gain) in Self::BANDS.into_iter().zip(self.gains) {
            if gain == 0.0 || centre >= rate / 2.0 {
                continue;
            }
            let a = 10f64.powf(f64::from(gain) / 40.0);
            let w0 = turns * f64::from(centre);
            let alpha = w0.sin() * (std::f64::consts::LN_2 / 2.0 * w0 / w0.sin()).sinh();
            let cosine = -2.0 * w0.cos();
            let power = |b0: f64, b2: f64| {
                let real = b0 + cosine * w.cos() + b2 * (2.0 * w).cos();
                let imaginary = -cosine * w.sin() - b2 * (2.0 * w).sin();
                real * real + imaginary * imaginary
            };
            total += 10.0 * (power(1.0 + alpha * a, 1.0 - alpha * a) / power(1.0 + alpha / a, 1.0 - alpha / a)).log10();
        }
        total as f32
    }

    /// The gain in decibels put on everything so that no frequency leaves louder
    /// than it came in: a song mastered to full scale has no room for a boost,
    /// so boosts are had by turning the rest down.
    pub fn headroom(&self, rate: f32) -> f32 {
        let mut peak = 0.0f32;
        let mut frequency = 20.0;
        while frequency <= (rate * 0.49).min(20_000.0) {
            peak = peak.max(self.response(frequency, rate));
            frequency *= 1.03;
        }
        -peak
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
    /// What the interface's round faces are cast in.
    #[serde(deserialize_with = "known")]
    pub metal: Metal,
    /// How much the panels' glass hides.
    pub glass: f32,
    pub reduce_motion: bool,
    pub background: Background,
    pub visualizer: Visualizer,
    #[serde(deserialize_with = "known")]
    pub cover: CoverShape,
    /// Off, the card holds one turn. The disc never moves.
    pub cover_motion: bool,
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
    /// Where the listener said Soloist is, when it isn't where Tint looks.
    pub soloist: Option<String>,
    /// The Spotify developer app the library signs in through. Public: PKCE has no secret.
    pub client_id: Option<String>,
    /// What the two halves of Stats were last looked at over.
    #[serde(with = "period")]
    pub stats_period: Period,
    #[serde(deserialize_with = "known")]
    pub stats_range: Range,
    /// What the listener last asked a mix to be.
    pub mix: Recipe,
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
        if self.background.preset == Preset::Custom && !self.background.automatic {
            // A build before this one kept the look tuned by hand only once it was left.
            self.background.custom = Some(self.background.now);
        }
        self.background.blur = held(self.background.blur, Background::BLUR, 1.0);
        self.background.figures = held(self.background.figures, Background::FIGURES, 1.0);
        for gain in &mut self.equalizer.gains {
            *gain = held(*gain, Equalizer::GAIN, 0.0);
        }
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
            metal: Metal::Chrome,
            glass: Self::DEFAULT_GLASS,
            reduce_motion: false,
            background: Background::default(),
            visualizer: Visualizer::default(),
            cover: CoverShape::Disc,
            cover_motion: true,
            split_lyrics: true,
            face: Face::default(),
            equalizer: Equalizer::default(),
            volume: 0.7,
            plays_here: false,
            soloist: None,
            client_id: None,
            stats_period: Period::Week,
            stats_range: Range::Weeks,
            mix: Recipe::default(),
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
            look.kind = Backdrop::Rain;
            look.tuning.speed = 0.5;
        });
        settings.visualizer.shape = Shape::Wave;
        settings.equalizer.gains[3] = -4.5;
        (settings.stats_period, settings.stats_range) = (Period::Month, Range::Year);
        let kept = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&kept).unwrap().held(), settings);
        // Names, not numbers: a choice added in the middle must not move the ones after it.
        assert!(kept.contains(r#""language":"ukrainian""#) && kept.contains(r#""kind":"rain""#), "{kept}");
    }

    #[test]
    fn a_file_from_another_version_opens_with_defaults_for_what_it_lacks_or_misnames() {
        let settings: Settings =
            serde_json::from_str(r#"{"size":"enormous","glass":7,"background":{"now":{"kind":"volcano"}},"metal":"gold","stats_period":"decade","unheard_of":1}"#).unwrap();
        let settings = settings.held();
        assert_eq!((settings.size, settings.glass, settings.background.now.kind), (Size::Standard, 0.9, Backdrop::Mercury));
        // There was gold once, and rose.
        assert_eq!((settings.metal, settings.stats_period), (Metal::Chrome, Period::Week));
        assert_eq!(settings.visualizer, Visualizer::default());
        assert_eq!(serde_json::from_str::<Settings>("{}").unwrap().held(), Settings::default());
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
        background.tune(|look| look.kind = Backdrop::Rain);
        assert_eq!(background.preset, Preset::Custom);
        background.choose(Preset::Intense);
        assert_eq!((background.now.kind, background.now.tuning.beams), (Backdrop::Beams, 8));
        background.choose(Preset::Club);
        background.choose(Preset::Custom);
        assert_eq!(background.now, Playing { kind: Backdrop::Rain, ..Playing::default() });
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
        picked.show(Backdrop::Rain);
        assert_eq!((picked.preset, picked.now.kind), (Preset::Custom, Backdrop::Rain));
    }

    #[test]
    fn a_band_moved_by_hand_leaves_its_curve_and_no_boost_can_clip() {
        let mut equalizer = Equalizer { on: true, gains: Curve::BassBoost.gains() };
        assert_eq!(equalizer.curve(), Some(Curve::BassBoost));
        // Each band is its own gain at its centre and a little of its neighbours'.
        assert!((equalizer.response(32.0, 48_000.0) - 7.9).abs() < 0.8, "{}", equalizer.response(32.0, 48_000.0));
        let headroom = equalizer.headroom(48_000.0);
        assert!((-9.5..=-6.0).contains(&headroom), "{headroom}");
        equalizer.set(9, 40.0);
        assert_eq!((equalizer.curve(), equalizer.gains[9]), (None, 12.0));
        equalizer.set(9, 0.0);
        assert_eq!(equalizer.curve(), Some(Curve::BassBoost));
        assert_eq!(Equalizer::default().headroom(44_100.0), 0.0);
        let cut = Equalizer { on: true, gains: Curve::BassReducer.gains() };
        assert!(cut.headroom(44_100.0) > -0.2, "a cut needs no room");
    }

    #[test]
    fn every_choice_has_a_name() {
        assert!(Preset::ALL.iter().all(|preset| !preset.label().is_empty()));
        assert_eq!(Preset::ALL.len(), Preset::GENERAL.len() + Preset::GENRES.len() + 1);
        assert_eq!(Preset::ALL.iter().filter(|preset| preset.playing().is_none()).count(), 1);
    }
}
