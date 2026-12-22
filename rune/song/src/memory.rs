//! The Mac's `SongMemory` (Sources/Floe/Visualization/SongMemory.swift): it knows a phrase
//! that comes back, and tells a verse from a chorus by what lay between the two.
//!
//! The song is kept as blocks of a third of a second, each with the notes of its tune
//! (twelve, whatever the octave) and how loud it was. A phrase is twelve blocks. One that
//! goes as an earlier one did is that phrase again, if something else was played in between:
//! louder now than then makes it the chorus, softer the verse.

use crate::frame::{MusicalTheme, Partials, Section};

/// Blocks kept: eleven minutes, the longest song a phrase can come back in.
const CAPACITY: usize = 2048;
/// Blocks to a phrase, and ticks to a block.
const PHRASE: usize = 12;
const TICKS: u32 = 10;

/// How strong each of the twelve notes is, from A up.
type Chroma = [f32; 12];

/// Added up from the first note on, as Swift's `(a * b).sum()` is.
fn alike(a: &Chroma, b: &Chroma) -> f32 {
    a.iter().zip(b).fold(0.0, |sum, (a, b)| sum + a * b)
}

/// The square root of a chroma's power.
fn length(notes: &Chroma) -> f32 {
    alike(notes, notes).sqrt()
}

#[derive(Clone, Copy)]
struct Block {
    notes: Chroma,
    /// The notes of the whole phrase that ends here, how loud it was, and which note went to
    /// which in it: a bit for each of the 144 pairs.
    profile: Chroma,
    steps: [u64; 3],
    mean: f32,
    energy: f32,
    support: f32,
    /// The strongest note, -1 with no tune.
    strongest: i8,
    motif: u8,
}

impl Block {
    const EMPTY: Block =
        Block { notes: [0.0; 12], profile: [0.0; 12], steps: [0; 3], mean: 0.0, energy: 0.0, support: 0.0, strongest: -1, motif: 0 };

    /// How little the phrase that ends here has of either of two others.
    fn distance(&self, original: &Block, recent: &Block) -> f32 {
        let difference = 1.0 - alike(&recent.profile, &self.profile).max(alike(&original.profile, &self.profile));
        let novel: u32 = (0..3).map(|word| (self.steps[word] & !(recent.steps[word] | original.steps[word])).count_ones()).sum();
        difference.max(novel.min(3) as f32 * 0.09)
    }
}

pub(crate) struct SongMemory {
    /// A ring, made once and written over.
    history: Box<[Block]>,
    /// Blocks written since the song began, and since it was last cut.
    end: usize,
    uninterrupted: usize,
    ticks: u32,
    silence: u32,
    pending: Block,
    candidate: usize,
    proposed: Section,
    anchor: Block,
    age: u32,
    theme: MusicalTheme,
}

impl SongMemory {
    pub fn new() -> SongMemory {
        SongMemory {
            history: vec![Block::EMPTY; CAPACITY].into_boxed_slice(),
            end: 0,
            uninterrupted: 0,
            ticks: 0,
            silence: 0,
            pending: Block::EMPTY,
            candidate: 0,
            proposed: Section::Unknown,
            anchor: Block::EMPTY,
            age: 0,
            theme: MusicalTheme::NONE,
        }
    }

    pub fn theme(&self) -> MusicalTheme {
        self.theme
    }

    /// The same song goes on after a gap, or from another place in it: what it has played is kept, and a
    /// phrase may still come back, but none reaches across the gap.
    pub fn interrupt(&mut self) {
        self.ticks = 0;
        self.uninterrupted = 0;
        self.silence = 0;
        self.pending = Block::EMPTY;
        self.candidate = 0;
        self.proposed = Section::Unknown;
        self.theme = MusicalTheme::NONE;
    }

    /// Another song: as new, in the memory it has.
    pub fn forget(&mut self) {
        self.interrupt();
        let used = self.end.min(CAPACITY);
        self.history[..used].fill(Block::EMPTY);
        self.end = 0;
        self.anchor = Block::EMPTY;
        self.age = 0;
    }

    /// One analysis frame. `powers`: each tone's, with its overtones' (`PitchHistory`); `centre`: how much
    /// of it both channels share; `level`: the loudness, 0 to 1; `energy`: that and how full the spectrum is.
    pub fn listen(&mut self, tones: &Partials, powers: &[f32; 8], centre: &[f32; 8], level: f32, energy: f32) {
        self.silence = if level == 0.0 { self.silence + 1 } else { 0 };
        if self.silence == 30 {
            self.interrupt();
            return;
        }
        self.pending.energy += energy / 10.0;
        let total = tones.power();
        if level > 0.04 && total > 1e-10 {
            for index in 0..Partials::COUNT {
                let pitch = tones.frequency[index];
                let share = powers[index] / total;
                let counts = (220.0..=3000.0).contains(&pitch) && share > 0.025;
                if !counts {
                    continue;
                }
                let support = share * ((pitch - 200.0) / 200.0).min(1.0);
                self.pending.support += support;
                let weight = support * (0.22 + 0.78 * centre[index]);
                let semitones = 12.0 * (pitch / 110.0).log2();
                let lower = semitones as usize;
                let fraction = semitones - lower as f32;
                self.pending.notes[lower % 12] += weight * (1.0 - fraction);
                self.pending.notes[(lower + 1) % 12] += weight * fraction;
            }
        }
        self.ticks += 1;
        if self.ticks == TICKS {
            self.ticks = 0;
            self.finish_block();
            self.pending = Block::EMPTY;
        }
    }

    /// The block `offset` before the newest.
    fn block(&self, offset: usize) -> &Block {
        &self.history[self.slot(offset)]
    }

    fn slot(&self, offset: usize) -> usize {
        (self.end - 1 - offset) % CAPACITY
    }

    fn finish_block(&mut self) {
        let norm = length(&self.pending.notes);
        if self.pending.support >= 0.55 && norm > 0.13 {
            self.pending.notes = self.pending.notes.map(|note| note / norm);
            let mut best = 0;
            for note in 1..12 {
                if self.pending.notes[note] > self.pending.notes[best] {
                    best = note;
                }
            }
            self.pending.strongest = best as i8;
        } else {
            self.pending.notes = [0.0; 12];
        }
        self.end += 1;
        self.uninterrupted += 1;
        let slot = self.slot(0);
        self.history[slot] = self.pending;
        if self.uninterrupted < PHRASE {
            return;
        }

        let (mut profile, mut mean, mut last) = ([0.0_f32; 12], 0.0_f32, [0.0_f32; 12]);
        let (mut changes, mut voiced, mut classes, mut previous) = (0, 0, 0_u16, 0_usize);
        let mut steps = [0_u64; 3];
        for offset in 0..PHRASE {
            let sample = self.block(offset);
            mean += sample.energy;
            let Ok(strongest) = usize::try_from(sample.strongest) else { continue };
            if voiced > 0 && alike(&sample.notes, &last) < 0.6 {
                changes += 1;
                let step = strongest * 12 + previous;
                steps[step / 64] |= 1 << (step % 64);
            }
            previous = strongest;
            last = sample.notes;
            for (sum, note) in profile.iter_mut().zip(&last) {
                *sum += note;
            }
            classes |= 1 << strongest;
            voiced += 1;
        }
        let whole = length(&profile).max(0.001);
        let newest = &mut self.history[slot];
        newest.mean = mean / PHRASE as f32;
        newest.steps = steps;
        newest.profile = profile.map(|note| note / whole);
        // A drone, a chord that is held and drums alone are no tune.
        if voiced < 9 || changes < 3 || classes.count_ones() < 3 || self.silence >= 10 {
            self.candidate = 0;
            self.proposed = Section::Unknown;
            self.theme = MusicalTheme::NONE;
            return;
        }

        let matched = self.best_lag();
        let current = *self.block(0);
        let section = (matched > 0 && matched.abs_diff(self.candidate) <= 1).then(|| self.contrast(matched)).flatten();
        if let Some(section) = section {
            if usize::from(self.theme.lag_blocks) != matched {
                self.theme.section = Section::Unknown;
            }
            if self.proposed == section {
                self.theme.section = section;
            }
            self.proposed = section;
            self.theme.motif = self.block(matched).motif;
            self.theme.lag_blocks = matched as u16;
            self.anchor = current;
            self.age = 0;
        } else {
            self.proposed = Section::Unknown;
            self.theme.section = Section::Unknown;
            self.theme.lag_blocks = 0;
            if self.theme.motif == 0 || (self.age >= 15 && current.distance(&self.anchor, &self.anchor) > 0.24) {
                self.theme.motif = if self.theme.motif == 0 { 1 + previous as u8 } else { 1 + (self.theme.motif + 4) % 12 };
                self.anchor = current;
                self.age = 0;
            }
        }
        self.candidate = matched;
        self.age += 1;
        self.history[slot].motif = self.theme.motif;
    }

    /// How many blocks ago this phrase was played before, 0 if it wasn't.
    fn best_lag(&self) -> usize {
        let oldest = self.end.min(CAPACITY) - PHRASE;
        let (mut best, mut error) = (0, 2.85_f32);
        for lag in 2 * PHRASE..=oldest {
            if self.block(lag).motif == 0 {
                continue;
            }
            let mut cost = 0.0_f32;
            for offset in 0..PHRASE {
                let (now, then) = (self.block(offset), self.block(lag + offset));
                cost += if now.strongest < 0 && then.strongest < 0 { 0.4 } else { 1.0 - alike(&now.notes, &then.notes) };
                if cost > 3.2 {
                    break;
                }
            }
            if lag == usize::from(self.theme.lag_blocks) && cost < 3.2 {
                return lag;
            }
            if cost < error {
                (best, error) = (lag, cost);
            }
        }
        best
    }

    /// What was played between the phrase now and the one `lag` ago says which of the two this is. Nothing
    /// if it was the same all along: a loop is no verse and no chorus.
    fn contrast(&self, lag: usize) -> Option<Section> {
        let (recent, original) = (self.block(0), self.block(lag));
        let (mut best, mut section) = (0.24_f32, None);
        for offset in (PHRASE..=lag - PHRASE).step_by(3) {
            let other = self.block(offset);
            if other.mean <= 0.08 {
                continue;
            }
            let difference = other.distance(original, recent);
            if difference <= 0.12 {
                continue;
            }
            let low = original.mean.min(recent.mean) - other.mean;
            let high = original.mean.max(recent.mean) - other.mean;
            let contrast = difference + low.max(-high).max(0.0);
            if contrast > best {
                best = contrast;
                section = Some(if low > 0.033 {
                    Section::Chorus
                } else if high < -0.033 {
                    Section::Verse
                } else {
                    Section::Unknown
                });
            }
        }
        section
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_tone() -> (Partials, [f32; 8]) {
        let mut tones = Partials::default();
        tones.amplitude[0] = 0.1;
        let powers = tones.amplitude.map(|amplitude| amplitude * amplitude);
        (tones, powers)
    }

    /// Twelve minutes, which is longer than it remembers, of a verse and a hook over and over.
    #[test]
    fn a_phrase_is_known_to_the_end_of_a_long_song() {
        const NOTES: [f32; 24] = [
            440.0, 554.0, 659.0, 494.0, 554.0, 440.0, 659.0, 554.0, 494.0, 440.0, 554.0, 659.0, //
            784.0, 1047.0, 932.0, 698.0, 784.0, 932.0, 1047.0, 698.0, 932.0, 1047.0, 784.0, 698.0,
        ];
        let (mut memory, (mut tones, powers), mut known) = (SongMemory::new(), one_tone(), 0);
        for tick in 0..21_600 {
            tones.frequency[0] = NOTES[tick / 15 % NOTES.len()];
            memory.listen(&tones, &powers, &[1.0; 8], 0.6, 0.6);
            known += usize::from(tick > 21_000 && memory.theme().lag_blocks > 0);
        }
        assert!(known > 300, "in {known} of the last 600 ticks");
    }

    /// Notes drawn from one octave at random for twelve minutes: nothing in them ever comes back.
    #[test]
    fn a_long_song_of_unrelated_notes_has_no_phrase() {
        let (mut memory, (mut tones, powers), mut seed) = (SongMemory::new(), one_tone(), 173_u64);
        for tick in 0..21_600 {
            if tick % 10 == 0 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                tones.frequency[0] = 440.0 * (((seed >> 32) % 12) as f32 / 12.0).exp2();
            }
            memory.listen(&tones, &powers, &[1.0; 8], 0.6, 0.6);
            assert!(tick <= 120 || memory.theme().lag_blocks == 0, "at {tick}");
        }
    }
}
