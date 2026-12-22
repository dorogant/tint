//! What is heard in a song: the checks the Mac's tests make of its analyzer and of the song's memory
//! (Tests/Phase4Tests.swift and Tests/BackgroundTests.swift), with its sounds and its limits.

mod common;

use common::{BLOCK, HOOK, RATE, Track, VERSE, play, tones};
use std::f32::consts::TAU;
use tint_song::analyzer::{Analyzer, SIZE, band_frequency};
use tint_song::{MusicLayers, MusicalTheme, Section, SpectrumFrame};

fn tone(frequency: f32) -> Vec<f32> {
    (0..SIZE).map(|n| 0.7 * (TAU * frequency * n as f32 / RATE).sin()).collect()
}

fn loudest(values: &[f32]) -> usize {
    (0..values.len()).max_by(|&a, &b| values[a].total_cmp(&values[b])).unwrap()
}

fn peak(values: &[f32]) -> f32 {
    values.iter().copied().fold(0.0, f32::max)
}

/// The frames from `second` on with a hit.
fn hits(frames: &[SpectrumFrame], of: impl Fn(&MusicLayers) -> f32, second: usize) -> Vec<usize> {
    (second * 30..frames.len()).filter(|&i| of(&frames[i].layers) > 0.0).collect()
}

/// A layer's mean from the first second on.
fn mean(frames: &[SpectrumFrame], of: impl Fn(&MusicLayers) -> f32) -> f32 {
    frames[30..].iter().map(|frame| of(&frame.layers)).sum::<f32>() / (frames.len() - 30) as f32
}

const GROOVE: Track = Track { kick: 0.8, bass: 0.15, pad: 0.1, hats: 0.08, snare: 0.3, ..Track::NONE };

#[test]
fn a_tone_lands_in_its_band_whichever_channel_has_it() {
    let zero = vec![0.0; SIZE];
    assert_eq!(Analyzer::new().process(&zero, &zero), SpectrumFrame::QUIET);
    for frequency in [220.0, 1000.0, 8000.0] {
        let input = tone(frequency);
        let frame = Analyzer::new().process(&input, &input);
        let band = loudest(&frame.bands);
        assert!((band_frequency(band) / frequency).log2().abs() < 0.35, "{frequency} Hz was heard in band {band}");
        assert!(frame.rms > 0.3 && frame.bands[band] > 0.6);
        assert!(frame.bands.iter().all(|value| (0.0..=1.0).contains(value)));
    }
    let input = tone(1000.0);
    let inverted: Vec<f32> = input.iter().map(|sample| -sample).collect();
    let apart = Analyzer::new().process(&input, &inverted);
    assert!(apart.rms > 0.3 && peak(&apart.bands) > 0.4, "opposite channels cancel");
    let right = Analyzer::new().process(&zero, &input);
    assert!(right.rms > 0.2 && peak(&right.bands) > 0.4, "the right channel isn't heard");
}

#[test]
fn a_steady_band_settles_and_a_new_sound_stands_out() {
    let (mut analyzer, low) = (Analyzer::new(), tone(220.0));
    let settled = (0..150).map(|_| analyzer.process(&low, &low)).last().unwrap();
    let band = loudest(&settled.bands);
    assert!(settled.levels[band] < 0.75, "a steady band stays pinned at {}", settled.levels[band]);
    let mixed: Vec<f32> = low.iter().zip(tone(4000.0)).map(|(a, b)| a + b).collect();
    let hit = analyzer.process(&mixed, &mixed);
    let above = band + 1 + loudest(&hit.bands[band + 1..]);
    assert!(hit.levels[above] > settled.levels[band] + 0.1);
}

#[test]
fn what_a_gap_or_a_reset_ended_is_never_heard_again() {
    let (zero, input) = (vec![0.0; SIZE], tone(1000.0));
    let mut analyzer = Analyzer::new();
    let filled = input.chunks(256).map(|part| analyzer.process(part, part)).last().unwrap();
    assert!(filled.rms > 0.3 && peak(&filled.bands) > 0.5);
    analyzer.reset(false);
    // After a jump the feed throws away what it held, so the first block is empty.
    assert_eq!(analyzer.process(&[], &[]), SpectrumFrame::QUIET);
    assert_eq!(analyzer.process(&zero, &zero), SpectrumFrame::QUIET);

    let mut analyzer = Analyzer::new();
    let loud = analyzer.process(&input, &input);
    let drained = (0..30).map(|_| analyzer.process(&[], &[])).last().unwrap();
    assert!(drained.rms < 0.001 && peak(&drained.bands) < 0.001 && peak(&drained.levels) < 0.001, "{drained:?}");
    let resumed = analyzer.process(&zero[..1024], &zero[..1024]);
    assert!(resumed.rms <= drained.rms && resumed.partials.amplitude == [0.0; 8], "a short block brought the last note back");
    let rested = (0..90).map(|_| analyzer.process(&zero, &zero)).last().unwrap();
    assert_eq!(rested, SpectrumFrame::QUIET, "a long silence comes to rest exactly");

    // Samples that are no numbers are silence, and nothing of them stays.
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut broken = input.clone();
        broken[1000] = bad;
        let mut analyzer = Analyzer::new();
        let heard = analyzer.process(&broken, &input);
        assert!(heard.rms.is_finite() && heard.bands.iter().chain(&heard.levels).all(|value| value.is_finite()));
        analyzer.reset(false);
        assert_eq!(analyzer.process(&input, &input), loud);
    }
}

#[test]
fn a_tone_is_heard_at_its_pitch_and_as_one_tone() {
    for pitch in [240.0, 441.3, 1020.0, 2917.0, 6200.0] {
        let heard = tones(&[(pitch, 0.4, 0.5)], &mut Analyzer::new()).last().unwrap().partials;
        assert!((heard.frequency[0] - pitch).abs() < 2.5, "a {pitch} Hz tone was heard at {} Hz", heard.frequency[0]);
        assert!(heard.amplitude[0] > 4.0 * heard.amplitude[1], "and not as one tone: {:?}", heard.amplitude);
    }
    // Of a block longer than the window the newest part counts.
    let mut long = vec![0.0; 1000];
    long.extend(tone(1000.0));
    assert_eq!(Analyzer::new().process(&long, &long), Analyzer::new().process(&long[1000..], &long[1000..]));
}

#[test]
fn every_instrument_is_heard_in_its_own_layer() {
    assert!(play(&[(Track::NONE, 3.0)]).iter().all(|frame| frame.layers == MusicLayers::SILENT));
    let kicks = play(&[(Track { kick: 0.9, ..Track::NONE }, 6.0)]);
    let hats = play(&[(Track { pad: 0.05, hats: 0.12, ..Track::NONE }, 6.0)]);
    let snares = play(&[(Track { snare: 0.4, ..Track::NONE }, 6.0)]);
    let sung = play(&[(Track { vocal: 0.3, ..Track::NONE }, 6.0)]);
    let found = |frames: &[SpectrumFrame]| {
        [hits(frames, |l| l.kick, 0).len(), hits(frames, |l| l.snare, 0).len(), hits(frames, |l| l.hat, 0).len()]
    };
    let [kick, snare, hat] = found(&kicks);
    assert!((11..=13).contains(&kick) && snare <= 1 && hat == 0, "twelve kicks: {kick}, {snare} snares, {hat} hats");
    let [kick, snare, hat] = found(&hats);
    assert!(kick == 0 && snare <= 1 && hat >= 40, "forty-eight hats: {kick} kicks, {snare} snares, {hat}");
    let [_, snare, _] = found(&snares);
    assert!((5..=7).contains(&snare), "a snare a second: {snare}");
    let [kick, _, hat] = found(&sung);
    assert!(kick == 0 && hat == 0, "a sung vowel is no drum: {kick}, {hat}");
    let alone = play(&[(Track { hats: 0.15, ..Track::NONE }, 6.0)]);
    assert!(hits(&alone, |l| l.snare, 0).len() <= 1, "a hat has no snare's body");

    let layers = |frames: &[SpectrumFrame]| {
        [mean(frames, |l| l.bass), mean(frames, |l| l.low_mid), mean(frames, |l| l.mid), mean(frames, |l| l.high)]
    };
    let [bass, _, _, high] = layers(&kicks);
    assert!(bass > high + 0.2, "kicks: {bass} in the bass, {high} in the highs");
    let [bass, _, _, high] = layers(&hats);
    assert!(high > bass + 0.2, "hats: {bass} in the bass, {high} in the highs");
    let [bass, _, mid, high] = layers(&sung);
    assert!(mid > bass + 0.15 && mid > high + 0.15, "a voice: {bass}, {mid} and {high}");
    // The bass pumps with the kicks and doesn't sit flat.
    let pump: Vec<f32> = kicks[60..90].iter().map(|frame| frame.layers.bass).collect();
    assert!(peak(&pump) - pump.iter().copied().fold(1.0, f32::min) > 0.4, "{pump:?}");
}

#[test]
fn the_lead_is_who_sings_and_not_the_band() {
    let sung = play(&[(Track { vocal: 0.3, ..Track::NONE }, 6.0)]);
    let guitars = play(&[(Track { spread: 0.3, ..Track::NONE }, 6.0)]);
    let both = play(&[(Track { vocal: 0.3, spread: 0.3, ..Track::NONE }, 6.0)]);
    let snares = play(&[(Track { snare: 0.4, ..Track::NONE }, 6.0)]);
    let lead = |frames: &[SpectrumFrame]| mean(frames, |l| l.lead);
    assert!(lead(&sung) > 0.3, "a voice fills the lead by {}", lead(&sung));
    let mid = mean(&guitars, |l| l.mid);
    assert!(mid > 0.3 && lead(&guitars) < 0.4 * mid, "a chord spread wide: {mid} in the mids, {} in the lead", lead(&guitars));
    assert!(lead(&both) > 0.3 && lead(&both) > 1.6 * lead(&guitars), "a voice through it: {}", lead(&both));
    assert!(lead(&snares) < 0.05, "a snare is no lead: {}", lead(&snares));
    let soft = play(&[(Track { vocal: 0.008, ..Track::NONE }, 6.0)]);
    assert!(lead(&soft) > 0.25, "a quiet voice still is one: {}", lead(&soft));
    // How wide it is goes by the sides alone.
    let width = |frames: &[SpectrumFrame]| mean(frames, |l| l.width);
    assert!(width(&guitars) > 0.8 && width(&sung) < 0.05, "{} and {}", width(&guitars), width(&sung));
    assert!([&guitars, &both].iter().all(|frames| hits(frames, |l| l.kick + l.snare + l.hat, 1).is_empty()), "a held chord is no drum");
}

#[test]
fn the_sides_are_heard_apart_from_the_centre_at_the_same_power() {
    let (mut mono, mut side) = (Analyzer::new(), Analyzer::new());
    let (mut centred, mut spread) = (SpectrumFrame::QUIET, SpectrumFrame::QUIET);
    for frame in 0..90 {
        let left: Vec<f32> = (0..BLOCK).map(|n| 0.1 * (TAU * 880.0 * (frame * BLOCK + n) as f32 / RATE).sin()).collect();
        let right: Vec<f32> = left.iter().map(|sample| -sample).collect();
        (centred, spread) = (mono.process(&left, &left), side.process(&left, &right));
    }
    assert!(centred.bands == spread.bands && centred.rms == spread.rms, "the same power in every band");
    assert!(centred.layers.width == 0.0 && spread.layers.width > 0.95, "{} and {}", centred.layers.width, spread.layers.width);
    assert!(centred.layers.lead > 3.0 * spread.layers.lead, "{} and {}", centred.layers.lead, spread.layers.lead);
}

#[test]
fn hits_are_found_under_a_chord_and_however_loud_the_master_is() {
    let buried = play(&[(Track { snare: 0.25, spread: 0.6, ..Track::NONE }, 6.0)]);
    let snares = hits(&buried, |l| l.snare, 0).len();
    assert!((5..=7).contains(&snares), "{snares} of 6 snares under a loud chord");
    let quiet = play(&[(Track { gain: 0.05, ..GROOVE }, 6.0)]);
    let kicks = hits(&quiet, |l| l.kick, 0).len();
    assert!((10..=14).contains(&kicks), "{kicks} of 12 kicks 26 dB down");
    let detailed = play(&[(Track { vocal: 0.1, gain: 0.05, ..GROOVE }, 6.0)]);
    let (hats, lead) = (hits(&detailed, |l| l.hat, 0).len(), mean(&detailed, |l| l.lead));
    assert!(hats >= 25 && lead > 0.15, "{hats} quiet hats, and a lead of {lead}");
    let clipped = play(&[(Track { gain: 2.5, clip: true, ..GROOVE }, 6.0)]);
    let (kicks, hats) = (hits(&clipped, |l| l.kick, 0).len(), hits(&clipped, |l| l.hat, 0).len());
    assert!((10..=15).contains(&kicks) && hats < 60, "a clipped master: {kicks} kicks, {hats} hats");
    // What is only a noise floor isn't lifted to a song.
    let hiss = play(&[(Track { hats: 0.1, gain: 0.0001, ..Track::NONE }, 3.0)]);
    assert!(hits(&hiss, |l| l.hat, 0).is_empty() && mean(&hiss, |l| l.high) < 0.001);
    // Soft hats over a held bass, each on its time.
    let hats = hits(&play(&[(Track { bass: 0.5, hats: 0.065, ..Track::NONE }, 6.0)]), |l| l.hat, 0);
    let timed = (0..48).filter(|hat| hats.iter().any(|frame| frame.abs_diff((*hat as f32 * 3.75) as usize) <= 1)).count();
    assert!(timed >= 40 && hats.len() < timed + 3, "{timed} of 48 on time, {} in all", hats.len());
}

#[test]
fn a_hit_at_the_very_end_of_a_block_is_heard_in_it() {
    let (zero, mut late) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
    for (n, sample) in late.iter_mut().enumerate().skip(BLOCK - 120) {
        *sample = if n % 2 == 0 { 0.2 } else { -0.2 };
    }
    let mut analyzer = Analyzer::new();
    let crack = analyzer.process(&zero, &late).layers.edge;
    assert!(crack > 0.9, "an edge of {crack}");
    assert_eq!(analyzer.process(&zero, &[]).layers.edge, 0.0, "a gap doesn't repeat it");
}

#[test]
fn a_steady_groove_locks_the_tempo_and_its_end_lets_it_go() {
    let song = play(&[(Track { vocal: 0.1, ..GROOVE }, 12.0)]);
    let last = song.last().unwrap().layers;
    assert!((last.tempo - 120.0).abs() < 2.0 && last.confidence > 0.5, "{} BPM, {}", last.tempo, last.confidence);
    let off: Vec<f32> = hits(&song, |l| l.kick, 6).iter().map(|&i| (song[i].layers.beats - song[i].layers.beats.round()).abs()).collect();
    assert!(off.iter().filter(|off| **off < 0.15).count() + 1 >= off.len(), "kicks off the beat by {off:?}");
    let fading = play(&[(GROOVE, 8.0), (Track { pad: 0.08, ..Track::NONE }, 6.0)]);
    let confidence = fading.last().unwrap().layers.confidence;
    assert!(confidence < 0.3, "six seconds without drums, and still sure by {confidence}");
    let silent = play(&[(GROOVE, 8.0), (Track::NONE, 4.0)]);
    assert_eq!(silent.last().unwrap().layers, MusicLayers::SILENT);
}

#[test]
fn a_melody_has_its_height_and_a_chord_its_harmony() {
    let mut analyzer = Analyzer::new();
    // One side only: the centre has half of it, and it is a melody all the same.
    let mut panned = |pitch: f32| {
        let mut heard = MusicLayers::SILENT;
        for tick in 0..45 {
            let left: Vec<f32> = (0..BLOCK).map(|n| 0.18 * (TAU * pitch * (tick * BLOCK + n) as f32 / RATE).sin()).collect();
            heard = analyzer.process(&left, &[0.0; BLOCK]).layers;
        }
        heard
    };
    let (low, high) = (panned(510.0), panned(1320.0));
    assert!(low.contour < -0.04 && high.contour > 0.1, "{} and {}", low.contour, high.contour);
    assert!(high.lead > 0.5 * high.mid, "{} of {}", high.lead, high.mid);
    let chord = mean(&play(&[(Track { spread: 0.3, ..Track::NONE }, 3.0)]), |l| l.harmony);
    assert!(chord > high.harmony + 0.1, "a chord's harmony is {chord}, a single note's {}", high.harmony);
}

/// Half a second a note.
fn phrase(notes: &[f32], level: f32) -> Vec<(f32, f32, f32)> {
    notes.iter().map(|note| (*note, level, 0.5)).collect()
}

fn themes(frames: &[SpectrumFrame]) -> Vec<MusicalTheme> {
    frames.iter().map(|frame| frame.layers.theme).collect()
}

fn sung(notes: &[Vec<(f32, f32, f32)>]) -> Vec<MusicalTheme> {
    themes(&tones(&notes.concat(), &mut Analyzer::new()))
}

fn never_returns(themes: &[MusicalTheme]) -> bool {
    themes.iter().all(|theme| theme.lag_blocks == 0)
}

#[test]
fn a_phrase_that_comes_back_is_known_and_is_the_verse_or_the_chorus() {
    let (soft, loud) = (phrase(&VERSE, 0.026), phrase(&HOOK, 0.32));
    let song = sung(&[soft.clone(), loud.clone(), soft, loud]);
    assert!(never_returns(&song[..360]), "nothing comes back the first time");
    let first = song.iter().position(|theme| theme.lag_blocks > 0).expect("the verse came back");
    assert!((360..=510).contains(&first), "it was known {} ticks after it began", first - 360);
    for (tick, section) in [(539, Section::Verse), (719, Section::Chorus)] {
        let now = song[tick];
        // Twelve seconds ago, a third of a second to a block.
        assert_eq!((now.lag_blocks, now.section), (36, section), "at {tick}");
        assert!(now.motif != 0 && now.motif == song[tick - 360].motif, "it looks as it did: {now:?}, {:?}", song[tick - 360]);
    }
    assert_ne!(song[179].motif, song[359].motif, "the two look apart");

    // In one key, 3 dB apart, the same notes the other way round.
    let backwards: Vec<f32> = VERSE.iter().rev().copied().collect();
    let (forward, backward) = (phrase(&VERSE, 0.18), phrase(&backwards, 0.25));
    let close = sung(&[forward.clone(), backward.clone(), forward, backward]);
    for (end, section) in [(540, Section::Verse), (720, Section::Chorus)] {
        assert!(close[end - 30..end].iter().all(|theme| theme.lag_blocks == 36 && theme.section == section), "{:?}", close[end - 1]);
    }
    assert_ne!(close[179].motif, close[359].motif);
}

#[test]
fn a_phrase_is_known_quieter_faster_and_a_little_late() {
    let (soft, loud) = (phrase(&VERSE, 0.026), phrase(&HOOK, 0.32));
    let returns = |themes: &[MusicalTheme], lags: std::ops::RangeInclusive<u16>| {
        themes[themes.len() - 45..].iter().filter(|theme| lags.contains(&theme.lag_blocks)).count()
    };
    let late = sung(&[soft.clone(), loud.clone(), vec![(0.0, 0.0, 0.17)], phrase(&VERSE, 0.0026)]);
    assert!(returns(&late, 36..=37) > 0, "half a block late and 20 dB down");
    let faster: Vec<_> = VERSE.iter().map(|note| (*note, 0.026, 0.475)).collect();
    assert!(returns(&sung(&[soft, loud.clone(), faster]), 35..=36) > 0, "a little faster");
    for (length, times) in [(4.0, 4), (7.0, 2)] {
        let rapid: Vec<_> = VERSE.repeat(times).iter().map(|note| (*note, 0.16, length / 30.0)).collect();
        let known = returns(&sung(&[rapid.clone(), loud.clone(), vec![(0.0, 0.0, 0.17)], rapid]), 1..=u16::MAX);
        assert!(known >= 20, "notes of {length} ticks were known in {known} of the last 45");
    }
}

#[test]
fn what_is_no_phrase_never_comes_back() {
    let backwards: Vec<f32> = VERSE.iter().rev().copied().collect();
    let other_order = sung(&[phrase(&VERSE, 0.026), phrase(&HOOK, 0.32), phrase(&backwards, 0.026)]);
    assert!(never_returns(&other_order), "the same notes in another order");
    let turn = [440.0, 554.0, 659.0, 494.0];
    assert!(never_returns(&sung(&[phrase(&turn.repeat(30), 0.25)])), "a loop that never stopped");
    let louder = [0.02, 0.4, 0.02].map(|level| phrase(&turn.repeat(3), level));
    assert!(never_returns(&sung(&louder)), "a loop somebody turned up and down");
    let drums = play(&[(Track { kick: 0.5, hats: 0.2, snare: 0.2, ..Track::NONE }, 20.0)]);
    assert!(themes(&drums).iter().all(|theme| *theme == MusicalTheme::NONE), "drums have no tune");
    assert!(sung(&[vec![(440.0, 0.2, 20.0)]]).iter().all(|theme| *theme == MusicalTheme::NONE), "nor has a drone");
}

#[test]
fn a_pause_keeps_the_phrases_and_another_song_or_a_jump_forgets_them() {
    let (soft, loud) = (phrase(&VERSE, 0.026), phrase(&HOOK, 0.32));
    let mut analyzer = Analyzer::new();
    tones(&[soft.clone(), loud.clone()].concat(), &mut analyzer);
    analyzer.reset(true);
    let resumed = themes(&tones(&soft, &mut analyzer));
    assert!(resumed[..119].iter().all(|theme| *theme == MusicalTheme::NONE), "a phrase reaches across the pause");
    assert_eq!(resumed.last().unwrap().lag_blocks, 36, "one from before the pause comes back");
    analyzer.reset(false);
    assert!(never_returns(&themes(&tones(&soft, &mut analyzer))), "the last song's phrase came back");
    let gap = themes(&tones(&[loud, vec![(0.0, 0.0, 2.0)], soft].concat(), &mut analyzer));
    assert!(never_returns(&gap[210..340]), "a phrase reaches across a silence");
}

/// The tune is followed through chords as loud as it, and through a change of the sound that plays it.
#[test]
fn a_tune_is_known_over_its_chords_and_the_chords_alone_are_not() {
    const CHORDS: [f32; 4] = [370.0, 587.0, 830.0, 622.0];
    const OTHER: [f32; 12] = [659.0, 440.0, 554.0, 659.0, 440.0, 494.0, 440.0, 659.0, 554.0, 494.0, 659.0, 554.0];
    let returns = |last: [f32; 12]| {
        let (mut analyzer, notes) = (Analyzer::new(), [VERSE, HOOK, last].concat());
        let heard = (0..540).filter(|tick| {
            let (pitch, chord) = (notes[tick / 15], CHORDS[tick / 15 % 4]);
            let brighter = if *tick < 360 { [0.09, 0.04] } else { [0.04, 0.09] };
            let sound = (0..BLOCK).map(|n| {
                let phase = TAU * ((tick % 15) * BLOCK + n) as f32 / RATE;
                let overtones = brighter[0] * (2.0 * phase * pitch).sin() + brighter[1] * (3.0 * phase * pitch).sin();
                let voice = 0.1 * (phase * pitch).sin() + overtones;
                let wide = 0.17 * ((phase * chord).sin() + 0.5 * (2.0 * phase * chord).sin());
                (voice + wide, voice - wide)
            });
            let (left, right): (Vec<f32>, Vec<f32>) = sound.unzip();
            analyzer.process(&left, &right).layers.theme.lag_blocks > 0
        });
        heard.count()
    };
    assert!(returns(VERSE) >= 20, "the tune came back");
    assert_eq!(returns(OTHER), 0, "only the chords did");
}
