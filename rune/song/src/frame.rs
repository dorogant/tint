//! One analysis frame of the playing music: the analyzer writes it, the live backgrounds and
//! the look that picks itself read it. Field for field the Mac's `SpectrumFrame`, `Partials`
//! and `MusicLayers`, in arrays of a fixed size, so that a frame is copied without allocating.

/// How many bands the spectrum is split into, each two semitones wide.
pub const BANDS: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectrumFrame {
    /// Absolute band energy, 0…1 across a 65 dB range.
    pub bands: [f32; BANDS],
    /// What the visuals draw: each band relative to its own recent range, so a
    /// song's fixed tilt (bass always louder) doesn't decide the shape.
    pub levels: [f32; BANDS],
    pub rms: f32,
    /// The same audio split into musical layers, for the live backgrounds.
    pub layers: MusicLayers,
    /// The loudest single tones in it, for whatever resonates.
    pub partials: Partials,
    /// The first frame after a cut: a seek, another song, a pause, a window nobody could see.
    /// What was heard before it says nothing of what comes. On the Mac this goes beside the
    /// frames (`BackgroundFeed.clear`); here a frame is all that a background is ever told.
    pub cut: bool,
}

impl SpectrumFrame {
    pub const QUIET: SpectrumFrame = SpectrumFrame {
        bands: [0.0; BANDS],
        levels: [0.0; BANDS],
        rms: 0.0,
        layers: MusicLayers::SILENT,
        partials: Partials::NONE,
        cut: false,
    };

    /// This frame, keeping the onsets of an earlier one nobody read, so a busy
    /// reader can't drop a kick between two analysis frames.
    pub fn folding(mut self, earlier: &SpectrumFrame) -> SpectrumFrame {
        self.layers.kick = self.layers.kick.max(earlier.layers.kick);
        self.layers.snare = self.layers.snare.max(earlier.layers.snare);
        self.layers.hat = self.layers.hat.max(earlier.layers.hat);
        self.layers.edge = self.layers.edge.max(earlier.layers.edge);
        self.cut |= earlier.cut;
        self
    }
}

impl Default for SpectrumFrame {
    fn default() -> Self {
        Self::QUIET
    }
}

/// The loudest tones sounding now, loudest first, with their pitch to a few
/// hertz: what a plate, a string or a glass would pick out of the music. The
/// bands can't say this; each is two semitones wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partials {
    /// Hz; 0 where there was no tone to report. Only the first `COUNT` are used;
    /// the array is eight wide to match the Mac's `SIMD8`.
    pub frequency: [f32; 8],
    /// Each tone's amplitude, 1 being full scale, tilted up 3 dB an octave
    /// about 1 kHz: music falls off about that much, and without the tilt the
    /// lowest note in the mix would be the loudest tone in every frame.
    pub amplitude: [f32; 8],
    /// Everything else in the range, tilted the same: noise, drums, a mix too
    /// dense to have single tones.
    pub rest: f32,
}

impl Partials {
    pub const COUNT: usize = 6;
    /// Tones are looked for from the low mids to where partials thin out, in Hz.
    pub const LOWEST: f32 = 150.0;
    pub const HIGHEST: f32 = 7000.0;
    pub const NONE: Partials = Partials { frequency: [0.0; 8], amplitude: [0.0; 8], rest: 0.0 };

    /// The power of everything in it, the tones' first, added up in Swift's order.
    pub(crate) fn power(&self) -> f32 {
        self.amplitude.iter().fold(0.0, |sum: f32, amplitude| sum + amplitude * amplitude) + self.rest * self.rest
    }
}

impl Default for Partials {
    fn default() -> Self {
        Self::NONE
    }
}

/// Which part of a song a phrase that came back belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Unknown,
    Verse,
    Chorus,
}

/// What the song's memory knows of the phrase that is playing (see `SongMemory`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MusicalTheme {
    /// 1 to 12 for a phrase, the same one each time it comes back; 0 while there is none.
    pub motif: u8,
    /// How long ago it was last heard, in blocks of a third of a second; 0 if this is the first time.
    pub lag_blocks: u16,
    pub section: Section,
}

impl MusicalTheme {
    pub const NONE: MusicalTheme = MusicalTheme { motif: 0, lag_blocks: 0, section: Section::Unknown };
}

/// The music as the live backgrounds hear it: four layers of the spectrum,
/// the hits in them and the beat. Envelopes and onset strengths are 0…1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicLayers {
    /// 40–157 Hz: the kick's body and the bassline.
    pub bass: f32,
    /// 157–485 Hz: snare and tom bodies, warmth.
    pub low_mid: f32,
    /// 485 Hz–4 kHz: vocals, leads, the snare's crack.
    pub mid: f32,
    /// 4–16 kHz: hats, cymbals, air.
    pub high: f32,
    /// Centred mids or a sustained, prominent pitched line in stereo.
    /// A solo, vocal or chord can produce it. No audio is reconstructed.
    pub lead: f32,
    /// How high the prominent line lies, -1 to 1 about 660 Hz, and how strong the tones
    /// that go with it are. Both go to zero without sustained pitches.
    pub contour: f32,
    pub harmony: f32,
    pub theme: MusicalTheme,
    /// A brief high-frequency edge, independent of the long FFT.
    pub edge: f32,
    /// Sustained side energy relative to total midrange power.
    pub width: f32,
    /// Level-aware evidence of sound, including narrow and quiet passages
    /// which the mean over all 48 absolute bands can miss.
    pub activity: f32,
    /// How hard a hit landed in the bass on this frame, otherwise 0.
    pub kick: f32,
    /// A hit across the low-mids and mids (snares, claps, stabs), otherwise 0.
    pub snare: f32,
    /// A hit in the highs (hats, shakers), otherwise 0.
    pub hat: f32,
    /// Beats counted since the tempo locked; the fraction is the phase within the beat.
    pub beats: f32,
    /// Beats per minute once locked, otherwise 0.
    pub tempo: f32,
    /// How regular the hits are, 0 (no pulse) to 1 (a steady four-on-the-floor).
    pub confidence: f32,
}

impl MusicLayers {
    pub const BASS_BANDS: std::ops::Range<usize> = 0..11;
    pub const LOW_MID_BANDS: std::ops::Range<usize> = 11..20;
    pub const MID_BANDS: std::ops::Range<usize> = 20..37;
    pub const HIGH_BANDS: std::ops::Range<usize> = 37..48;
    pub const SILENT: MusicLayers = MusicLayers {
        bass: 0.0, low_mid: 0.0, mid: 0.0, high: 0.0, lead: 0.0,
        contour: 0.0, harmony: 0.0, theme: MusicalTheme::NONE, edge: 0.0, width: 0.0, activity: 0.0,
        kick: 0.0, snare: 0.0, hat: 0.0, beats: 0.0, tempo: 0.0, confidence: 0.0,
    };
}

impl Default for MusicLayers {
    fn default() -> Self {
        Self::SILENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_keeps_the_stronger_onsets_and_a_cut() {
        let mut earlier = SpectrumFrame { cut: true, ..SpectrumFrame::QUIET };
        (earlier.layers.kick, earlier.layers.hat, earlier.layers.edge) = (0.8, 0.1, 0.6);
        let mut now = SpectrumFrame::QUIET;
        (now.layers.hat, now.layers.bass, now.layers.edge) = (0.4, 0.3, 0.2);
        let folded = now.folding(&earlier);
        assert_eq!([folded.layers.kick, folded.layers.hat, folded.layers.bass, folded.layers.edge], [0.8, 0.4, 0.3, 0.6]);
        assert!(folded.cut && !now.folding(&SpectrumFrame::QUIET).cut);
    }
}
