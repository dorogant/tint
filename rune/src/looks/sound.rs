//! What kind of song it is by ear, for one whose artist has no genres
//! (`SoundClassifier.swift` on the Mac).
//!
//! It hears the analysis frames the live background gets anyway, thirty a second,
//! and keeps a few sums over about ten seconds of music. Everything it decides
//! comes from those, so nothing is allocated for a frame and the same ten seconds
//! always come to the same look.

use crate::settings::Preset;
use tint_song::{MusicLayers, SpectrumFrame};

/// Frames with sound in them that make one decision.
const WINDOW: u32 = 300;
/// The tempo is found about four seconds after the analyzer starts on a song, so
/// what is said about the beat waits that many frames.
const WARMS_UP: u32 = 120;
/// Quieter than this is silence, an intro or a gap, and counts for nothing.
const AUDIBLE: f32 = 0.004;

/// What about ten seconds of a song sounded like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Features {
    /// Beats a minute, 0 if no beat was found, and how steady it was, 0 to 1.
    tempo: f32,
    steadiness: f32,
    /// Hits a second.
    kicks: f32,
    snares: f32,
    hats: f32,
    /// The share of the kicks that landed on a beat.
    on_beat: f32,
    /// How loud the bass and the top are on average, 0 to 1 across 65 dB.
    bass: f32,
    high: f32,
    /// How much the loudness moves from frame to frame: plucks and accents move
    /// it, pads and a squashed master hold it.
    dynamics: f32,
}

impl Features {
    /// About 1 with a kick on every beat, a half or less in half time.
    fn kicks_a_beat(&self) -> f32 {
        if self.tempo > 0.0 { self.kicks / (self.tempo / 60.0) } else { 0.0 }
    }

    /// The look it suits. Coarse on purpose: it has to tell a club groove from a
    /// half-time 808, a guitar band and a pad, and what it isn't sure of is Balanced.
    pub fn preset(&self) -> Preset {
        // How far the bass stands over the top: 808s push it up, cymbals and
        // distorted guitars pull it down. Against each other, so that a quiet
        // master reads as a loud one does.
        let tilt = self.bass - self.high;
        let drums = self.snares + self.hats;
        // No drums, though a low note may still pass for a kick.
        if drums < 0.5 {
            return if self.dynamics > 0.3 { Preset::Acoustic } else { Preset::Chill };
        }
        // Drums with no steady beat: sparse, booming 808s.
        if self.steadiness < 0.3 || self.tempo == 0.0 {
            return if tilt > 0.45 { Preset::HipHop } else { Preset::Balanced };
        }
        let every_beat = self.kicks_a_beat() > 0.9 && self.on_beat > 0.6;
        if every_beat && (110.0..=150.0).contains(&self.tempo) {
            return Preset::Club;
        }
        // Slow or in half time, with the bass carrying it.
        if (self.tempo < 105.0 || self.kicks_a_beat() < 0.75) && tilt > 0.35 {
            return Preset::HipHop;
        }
        // Snares and cymbals busier than the kick, under a bright top.
        if drums >= self.kicks && tilt < 0.4 {
            return Preset::Rock;
        }
        match () {
            () if every_beat => Preset::Club,
            () if tilt > 0.45 => Preset::HipHop,
            () => Preset::Balanced,
        }
    }
}

/// Sums over the frames heard so far.
#[derive(Clone, Debug, Default)]
pub(crate) struct Listener {
    /// Frames since it began on this song, silent ones too, for the tempo's sake.
    since: u32,
    frames: u32,
    /// Frames after the tempo had its time, and those it was known in.
    settled: u32,
    paced: u32,
    tempo: f32,
    steadiness: f32,
    kicks: u32,
    snares: u32,
    hats: u32,
    timed: u32,
    on_beat: u32,
    bass: f32,
    high: f32,
    dynamics: f32,
    loudness: f32,
}

impl Listener {
    /// Takes one frame in. What it made of the last ten seconds, when they are
    /// full; it then starts on the next ten, with the beat still known.
    pub fn hear(&mut self, frame: &SpectrumFrame) -> Option<Features> {
        self.since += 1;
        if frame.rms <= AUDIBLE {
            return None;
        }
        self.frames += 1;
        let layers = &frame.layers;
        self.kicks += u32::from(layers.kick > 0.0);
        self.snares += u32::from(layers.snare > 0.0);
        self.hats += u32::from(layers.hat > 0.0);
        let mean = |bands: std::ops::Range<usize>| frame.bands[bands.clone()].iter().sum::<f32>() / bands.len() as f32;
        self.bass += mean(MusicLayers::BASS_BANDS);
        self.high += mean(MusicLayers::HIGH_BANDS);
        let loudness = 20.0 * frame.rms.max(1e-5).log10();
        if self.frames > 1 {
            self.dynamics += (loudness - self.loudness).abs().min(12.0);
        }
        self.loudness = loudness;
        if self.since > WARMS_UP {
            self.settled += 1;
            self.steadiness += layers.confidence;
            if layers.tempo > 0.0 {
                self.paced += 1;
                self.tempo += layers.tempo;
                if layers.kick > 0.0 {
                    self.timed += 1;
                    self.on_beat += u32::from((layers.beats - layers.beats.round()).abs() < 0.15);
                }
            }
        }
        if self.frames < WINDOW {
            return None;
        }
        let heard = self.features();
        *self = Listener { since: self.since, ..Listener::default() };
        Some(heard)
    }

    /// True once it has heard anything but silence.
    pub fn hears(&self) -> bool {
        self.frames > 0
    }

    fn features(&self) -> Features {
        let share = |sum: f32, of: u32| if of > 0 { sum / of as f32 } else { 0.0 };
        let seconds = self.frames as f32 / 30.0;
        Features {
            tempo: share(self.tempo, self.paced),
            steadiness: share(self.steadiness, self.settled),
            kicks: self.kicks as f32 / seconds,
            snares: self.snares as f32 / seconds,
            hats: self.hats as f32 / seconds,
            on_beat: share(self.on_beat as f32, self.timed),
            bass: share(self.bass, self.frames),
            high: share(self.high, self.frames),
            dynamics: share(self.dynamics, self.frames - 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::songs::{Kind, frames, mastered};
    use super::*;

    #[test]
    fn a_song_sounds_like_the_look_it_does_on_the_mac_at_any_loudness() {
        let songs = [
            (Kind::Groove, Preset::Club),
            (Kind::Club, Preset::Club),
            (Kind::Trap, Preset::HipHop),
            (Kind::BoomBap, Preset::HipHop),
            (Kind::Rock, Preset::Rock),
            (Kind::Pad, Preset::Chill),
            (Kind::QuietPad, Preset::Chill),
            (Kind::Acoustic, Preset::Acoustic),
        ];
        // A quiet master, a plain one, and one squashed as a loud one is.
        for (gain, squashed) in [(0.3, false), (1.0, false), (3.0, true)] {
            for (kind, wanted) in songs {
                let mut listener = Listener::default();
                let heard = mastered(&[(kind, 10.0)], gain, squashed).iter().filter_map(|frame| listener.hear(frame)).last();
                let heard = heard.unwrap_or_else(|| panic!("{kind:?} fills no ten seconds"));
                assert_eq!(heard.preset(), wanted, "{kind:?} at {gain}: {heard:?}, {} kicks a beat", heard.kicks_a_beat());
            }
        }
    }

    #[test]
    fn silence_decides_nothing_and_counts_for_nothing() {
        let mut listener = Listener::default();
        assert!(frames(&[(Kind::Silence, 20.0)]).iter().all(|frame| listener.hear(frame).is_none()));
        assert!(!listener.hears());
        let mut late = Listener::default();
        assert!(frames(&[(Kind::Silence, 8.0), (Kind::Club, 9.0)]).iter().all(|frame| late.hear(frame).is_none()));
        assert!(late.hears());
    }
}
