//! What the backgrounds follow while a song plays that nobody here can hear: one on another
//! device, or in a player the system won't let Tint listen to.
//!
//! It says nothing about the song, and the visualizer, which claims to show it, is never given
//! it. It is a slow, soft breathing, as of a quiet passage: a pulse at 72 beats a minute with
//! the bass swelling under it, a voice that comes and goes, and for the sand a new tone every
//! bar, each on the pitch of a figure of the plate.
//!
//! Every part of it comes round after a whole number of frames of its own, and only the count of
//! frames is kept. So it is the same each time, and as exact after a day as in its first minute.

use std::f32::consts::TAU;
use tint_song::{BackgroundAnimator, MusicLayers, Partials, SpectrumFrame};

/// Analysis frames to a beat.
const BEAT: u64 = 25;
const BAR: u64 = 4 * BEAT;
/// How much of a full kick each beat of a bar is.
const STEPS: [f32; 4] = [0.7, 0.4, 0.55, 0.4];
/// Hz, one to a bar. The musical plate rings p by q waves at 50·(p² + q²): coarse and fine figures in turn.
const TONES: [f32; 12] = [650.0, 1000.0, 450.0, 1300.0, 850.0, 1700.0, 500.0, 1450.0, 800.0, 1250.0, 400.0, 2050.0];
/// Frames in which a tone climbs or falls to the next: the lines bend, let go, and the sand
/// runs together again along the new ones.
const GLIDE: u64 = 30;

#[derive(Clone, Debug)]
pub(crate) struct Murmur {
    /// Frames of it so far, and the share of the next that is due.
    count: u64,
    due: f32,
    /// Seconds since the analyzer last said anything, and since there was sound in what it said.
    /// Until it has, nobody listens.
    unsaid: f32,
    silent: f32,
    /// How much of it there is, 0 to 1. It swells out of what was heard last, and is gone at
    /// once when there is something to hear: the backgrounds ease into that by themselves.
    presence: f32,
    last: SpectrumFrame,
}

impl Default for Murmur {
    fn default() -> Murmur {
        Murmur { count: 0, due: 0.0, unsaid: f32::INFINITY, silent: f32::INFINITY, presence: 0.0, last: SpectrumFrame::QUIET }
    }
}

impl Murmur {
    /// After this many seconds without a word from the analyzer nobody listens.
    const DEAF_AFTER: f32 = 1.0;
    /// A rest in a song that is heard is a rest, and the sand lies still in it. No song rests
    /// this long, and a player that may not be listened to brings nothing but silence.
    const SILENT_AFTER: f32 = 4.0;
    /// Seconds until all of it is there.
    const SWELL: f32 = 1.8;
    /// Quieter than -66 dB is no sound.
    const SOUND: f32 = 0.0005;

    /// `dt` seconds on, with a song playing in a window that moves with it. `None` while the song
    /// is `heard`; otherwise what to follow instead.
    pub fn instead(&mut self, heard: &[SpectrumFrame], dt: f32) -> Option<Vec<SpectrumFrame>> {
        self.unsaid = if heard.is_empty() { self.unsaid + dt } else { 0.0 };
        self.silent = if heard.iter().any(|frame| frame.rms > Self::SOUND) { 0.0 } else { self.silent + dt };
        if self.unsaid <= Self::DEAF_AFTER && self.silent <= Self::SILENT_AFTER {
            (self.presence, self.due) = (0.0, 0.0);
            self.last = heard.last().copied().unwrap_or(self.last);
            return None;
        }
        self.due += dt / BackgroundAnimator::ANALYSIS_INTERVAL;
        let whole = self.due.floor();
        self.due -= whole;
        Some((0..whole as usize).map(|_| self.next()).collect())
    }

    fn next(&mut self) -> SpectrumFrame {
        self.presence = (self.presence + BackgroundAnimator::ANALYSIS_INTERVAL / Self::SWELL).min(1.0);
        let presence = self.presence * self.presence * (3.0 - 2.0 * self.presence);
        let frame = frame(self.count, presence, &self.last);
        self.count += 1;
        frame
    }
}

/// The first bar of it and the kick that opens the second, all of it there from the start.
pub(crate) fn opening() -> impl Iterator<Item = SpectrumFrame> {
    (0..=BAR).map(|count| frame(count, 1.0, &SpectrumFrame::QUIET))
}

/// From 0 to 1 and back in `period` frames, `shift` turns ahead.
fn wave(count: u64, period: u64, shift: f32) -> f32 {
    0.5 - 0.5 * (TAU * ((count % period) as f32 / period as f32 + shift)).cos()
}

/// The tone at a frame, in Hz.
fn tone(count: u64) -> f32 {
    let (bar, within) = ((count / BAR) as usize, count % BAR);
    let (last, pitch) = (TONES[(bar + TONES.len() - 1) % TONES.len()], TONES[bar % TONES.len()]);
    let share = if count < BAR { 1.0 } else { (within as f32 / GLIDE as f32).min(1.0) };
    let share = share * share * (3.0 - 2.0 * share);
    // Never quite steady, as a bowed string isn't, so that the lines sway while it is held.
    last * (pitch / last).powf(share) * (1.0 + 0.09 * (wave(count, 73, 0.25) - 0.5))
}

fn frame(count: u64, presence: f32, last: &SpectrumFrame) -> SpectrumFrame {
    let (beat, within) = (count / BEAT, count % BEAT);
    let step = STEPS[(beat % 4) as usize];
    let hit = |struck: bool, strength: f32| if struck { strength * presence } else { 0.0 };
    let ease = |from: f32, to: f32| from + (to - from) * presence;
    // Two bars in and out, and all of it rises and falls with that.
    let breath = wave(count, 2 * BAR, 0.25);
    let bass = 0.2 + 0.12 * breath + 0.5 * step * (-(within as f32) / 7.0).exp();
    let low_mid = 0.26 + 0.24 * wave(count, 211, 0.1);
    let mid = 0.26 + 0.26 * wave(count, 337, 0.6);
    let high = 0.18 + 0.2 * wave(count, 179, 0.35) + 0.08 * wave(count, 2 * BEAT, 0.5);
    let lead = 0.2 + 0.55 * wave(count, 3 * BAR, 0.1) * (0.6 + 0.4 * wave(count, 97, 0.2));
    let layers = MusicLayers {
        bass: ease(last.layers.bass, bass),
        low_mid: ease(last.layers.low_mid, low_mid),
        mid: ease(last.layers.mid, mid),
        high: ease(last.layers.high, high),
        lead: ease(last.layers.lead, lead),
        kick: hit(within == 0, step),
        snare: hit(within == 0 && beat % 8 == 6, 0.35),
        hat: hit(within == BEAT / 2 && beat % 2 == 1, 0.35),
        // Only its fraction is read, and that of its half.
        beats: (count % (32 * BEAT)) as f32 / BEAT as f32,
        tempo: 60.0 * 30.0 / BEAT as f32,
        confidence: 0.8,
        // No phrase, no harmony and no line of a melody: those would say something about the song.
        ..MusicLayers::SILENT
    };
    let bands = std::array::from_fn(|band| {
        let layer = if MusicLayers::BASS_BANDS.contains(&band) {
            bass
        } else if MusicLayers::LOW_MID_BANDS.contains(&band) {
            low_mid
        } else if MusicLayers::MID_BANDS.contains(&band) {
            mid
        } else {
            high
        };
        // They swell by a quarter less than the layers do. More of it, with the pulse on top, is a step up to the
        // backgrounds, and about once a minute the beams took another look at one.
        ease(last.bands[band], 0.3 + 0.375 * layer + 0.075 * breath)
    });
    let (pitch, loud) = (tone(count), (0.085 + 0.02 * breath) * presence);
    let mut partials = Partials { rest: 0.04 * loud, ..Partials::NONE };
    for (slot, (order, share)) in [(1.0, 1.0), (2.0, 0.42), (3.0, 0.22)].into_iter().enumerate() {
        (partials.frequency[slot], partials.amplitude[slot]) = (pitch * order, loud * share);
    }
    SpectrumFrame { bands, rms: ease(last.rms, 0.06 + 0.01 * breath), layers, partials, ..SpectrumFrame::QUIET }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tint_song::{BeatDetector, Change, MusicalTheme};

    const FRAME: f32 = 1.0 / 60.0;

    /// What a window follows for `seconds`, with a frame as loud as `heard` from the analyzer thirty times a second.
    fn follow(murmur: &mut Murmur, seconds: f32, heard: Option<f32>) -> Vec<SpectrumFrame> {
        let frames = (0..(seconds / FRAME).round() as usize).map(|index| {
            let heard = heard.filter(|_| index % 2 == 0).map(|rms| SpectrumFrame { rms, ..SpectrumFrame::QUIET });
            murmur.instead(heard.as_slice(), FRAME).unwrap_or_default()
        });
        frames.flatten().collect()
    }

    #[test]
    fn it_is_there_a_second_after_the_analyzer_fell_silent_and_gone_with_the_first_sound() {
        let mut murmur = Murmur::default();
        assert_eq!(follow(&mut murmur, 3.0, None).len(), 90, "nobody has ever listened: thirty a second from the start");
        assert!(murmur.instead(&[SpectrumFrame { rms: 0.2, ..SpectrumFrame::QUIET }], FRAME).is_none(), "there is something to hear");
        assert!(follow(&mut murmur, 2.0, Some(0.2)).is_empty());
        assert!(follow(&mut murmur, 0.9, None).is_empty(), "a song that starts late is no reason");
        let swelling = follow(&mut murmur, 3.0, None);
        assert!(swelling.len() > 80);
        // It starts from what was heard last, hits and all but nothing.
        let (first, last) = (&swelling[0], swelling.last().unwrap());
        assert!((first.rms - 0.2).abs() < 0.01 && first.layers.kick < 0.01 && first.bands[4] < 0.02, "{first:?}");
        assert!(last.rms > 0.05 && last.bands.iter().sum::<f32>() / 48.0 > 0.35, "{last:?}");
    }

    #[test]
    fn a_rest_in_a_song_is_left_alone_and_a_player_nobody_may_listen_to_is_not() {
        let mut murmur = Murmur::default();
        follow(&mut murmur, 5.0, Some(0.2));
        assert!(follow(&mut murmur, 3.8, Some(0.0)).is_empty(), "the song rests, and the sand with it");
        assert!(follow(&mut murmur, 3.0, Some(0.0)).len() > 80, "nothing but silence comes");
        // From the first where it never brought anything else.
        assert!(follow(&mut Murmur::default(), 1.0, Some(0.0)).len() > 25);
    }

    /// It has no tune, no chords and no parts, so nothing in the pictures may be cued by one, however long it lasts.
    #[test]
    fn nothing_in_it_is_taken_for_a_phrase_a_drop_or_other_instruments() {
        let mut detector = BeatDetector::new();
        for count in 0..30 * 60 * 60 {
            let frame = frame(count, 1.0, &SpectrumFrame::QUIET);
            let pulse = detector.update(&frame, BackgroundAnimator::ANALYSIS_INTERVAL);
            assert!(frame.layers.theme == MusicalTheme::NONE && !frame.cut, "at {count}: {frame:?}");
            assert!(pulse.harmony == 0.0 && pulse.contour == 0.0, "at {count}: {pulse:?}");
            // It begins out of silence, and that is a step up like any other.
            assert!(count < 300 || (pulse.change == Change::None && pulse.lift < 0.84), "at {count}: {pulse:?}");
        }
    }

    #[test]
    fn it_is_as_smooth_after_a_day_as_at_first_and_the_same_every_time() {
        let mut most = [0.0f32; 2];
        for (most, from) in most.iter_mut().zip([0, 30 * 60 * 60 * 24]) {
            // Longer than any part of it takes to come round but one, and that is checked in both.
            for count in from..from + 3000 {
                let (now, next) = (frame(count, 1.0, &SpectrumFrame::QUIET), frame(count + 1, 1.0, &SpectrumFrame::QUIET));
                assert_eq!(now, frame(count, 1.0, &SpectrumFrame::QUIET));
                let slow = |frame: &SpectrumFrame| [frame.layers.low_mid, frame.layers.mid, frame.layers.high, frame.layers.lead, frame.rms];
                for (now, next) in slow(&now).into_iter().zip(slow(&next)) {
                    *most = most.max((next - now).abs());
                }
                assert!((next.layers.bass - now.layers.bass).abs() < 0.36, "the bass swells with the pulse, at {count}");
                let phase = (next.layers.beats - now.layers.beats).rem_euclid(2.0);
                assert!((phase - 1.0 / BEAT as f32).abs() < 1e-3, "the beat goes on by {phase} at {count}");
                assert!(next.bands.iter().chain(&next.partials.amplitude).all(|value| (0.0..=1.0).contains(value)));
            }
        }
        assert!(most[0] < 0.04 && (most[1] - most[0]).abs() < 0.002, "the largest step at first and after a day: {most:?}");
    }

    #[test]
    fn every_bar_has_a_tone_of_its_own_on_a_figure_of_the_plate() {
        for (bar, pitch) in TONES.into_iter().enumerate() {
            let held = (GLIDE..BAR).map(|within| tone((bar as u64 + TONES.len() as u64) * BAR + within));
            let (low, high) = held.fold((f32::MAX, 0.0f32), |(low, high), now| (low.min(now), high.max(now)));
            assert!(low < pitch && pitch < high && high / low < 1.1, "{pitch} Hz is held between {low} and {high}");
            assert_ne!(pitch, TONES[(bar + 1) % TONES.len()]);
            let waves = pitch / 50.0;
            let whole = (0..8u32).any(|p| (1..8u32).any(|q| (p * p + q * q) as f32 == waves));
            assert!(whole, "the plate has no figure at {pitch} Hz");
        }
    }
}
