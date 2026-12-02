//! One analysis frame of the playing music. The analyzer (`tint-audio`) writes it and
//! the live backgrounds (`tint-backdrop`) read it. Field for field the same as
//! `SpectrumFrame`, `Partials` and `MusicLayers` in the Mac app
//! (Sources/Floe/Visualization/SpectrumAnalyzer.swift), with fixed arrays so a frame
//! is copied without allocating.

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
}

impl SpectrumFrame {
    pub const QUIET: SpectrumFrame = SpectrumFrame {
        bands: [0.0; BANDS],
        levels: [0.0; BANDS],
        rms: 0.0,
        layers: MusicLayers::SILENT,
        partials: Partials::NONE,
    };

    /// This frame, keeping the onsets of an earlier one nobody read, so a busy
    /// reader can't drop a kick between two analysis frames.
    pub fn folding(mut self, earlier: &SpectrumFrame) -> SpectrumFrame {
        self.layers.kick = self.layers.kick.max(earlier.layers.kick);
        self.layers.snare = self.layers.snare.max(earlier.layers.snare);
        self.layers.hat = self.layers.hat.max(earlier.layers.hat);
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
}

impl Default for Partials {
    fn default() -> Self {
        Self::NONE
    }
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
    /// The voice or the lead instrument: what in the mids is mixed to the centre
    /// and holds for a moment. Chords and pads spread to the sides, and a
    /// snare's crack, which `mid` takes in with the rest, are left out.
    pub lead: f32,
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
    fn folding_keeps_the_stronger_onsets() {
        let mut earlier = SpectrumFrame::QUIET;
        earlier.layers.kick = 0.8;
        earlier.layers.hat = 0.1;
        let mut now = SpectrumFrame::QUIET;
        now.layers.hat = 0.4;
        now.layers.bass = 0.3;
        let folded = now.folding(&earlier);
        assert_eq!(folded.layers.kick, 0.8);
        assert_eq!(folded.layers.hat, 0.4);
        assert_eq!(folded.layers.bass, 0.3);
    }
}
