//! What the live backgrounds make of a song: the checks the Mac's tests make of its motions
//! (Tests/BackgroundTests.swift), with its sounds and its limits, as far as they can be read from the numbers
//! the shaders are given. What the pictures look like is asked in prototypes/rune/src/tests/backdrop.rs.

mod common;

use common::{HOOK, Track, VERSE, play, tones};
use tint_song::rain::{HighwayMotion, RainMotion};
use tint_song::{
    Analyzer, BackgroundAnimator, BackgroundConfiguration, BackgroundKind, BeamRig, BeatDetector, Change, MusicalTheme, Pattern, Pulse,
    Section, SpectrumFrame,
};

const TICK: f32 = 1.0 / 30.0;
const KINDS: [BackgroundKind; 4] = [BackgroundKind::Fluid, BackgroundKind::Beams, BackgroundKind::Rain, BackgroundKind::Highway];
/// Kicks and all else a band has.
const FULL: Track = Track { kick: 0.9, bass: 0.25, pad: 0.2, hats: 0.1, snare: 0.3, vocal: 0.15, ..Track::NONE };
/// A soft chord, and a band that plays under it.
const QUIET: Track = Track { pad: 0.05, ..Track::NONE };
const GROOVE: Track = Track { kick: 0.9, bass: 0.2, pad: 0.15, hats: 0.08, snare: 0.25, vocal: 0.1, ..Track::NONE };

fn of(kind: BackgroundKind) -> BackgroundConfiguration {
    let colors = vec![[0.93, 0.42, 0.21], [0.72, 0.18, 0.34], [0.98, 0.79, 0.38], [0.36, 0.12, 0.41], [0.85, 0.61, 0.55]];
    BackgroundConfiguration { kind, colors, ..Default::default() }
}

fn animator(configuration: BackgroundConfiguration) -> BackgroundAnimator {
    let mut animator = BackgroundAnimator::new();
    animator.configure(configuration, false);
    animator
}

/// Plays frames as a 60 Hz display shows them, and `see`s each picture with its frame's number.
fn show(animator: &mut BackgroundAnimator, frames: &[SpectrumFrame], mut see: impl FnMut(&BackgroundAnimator, usize)) {
    for (i, frame) in frames.iter().enumerate() {
        animator.receive(frame);
        for _ in 0..2 {
            animator.step(TICK / 2.0);
            see(animator, i);
        }
    }
}

fn beats(frames: &[SpectrumFrame]) -> Vec<usize> {
    let mut detector = BeatDetector::new();
    (0..frames.len()).filter(|&i| detector.update(&frames[i], TICK).beat > 0.0).collect()
}

fn largest(values: &[f32]) -> f32 {
    values.iter().copied().fold(f32::MIN, f32::max)
}

// The beat

#[test]
fn a_beat_is_a_kick_and_there_are_never_more_than_three_a_second() {
    assert!(beats(&[SpectrumFrame::QUIET; 120]).is_empty());
    let pad = Track { pad: 0.1, ..Track::NONE };
    assert!(beats(&play(&[(pad, 4.0)])).is_empty(), "a soft pad has no beat");
    assert!(beats(&play(&[(Track { bass: 0.6, pad: 0.2, ..Track::NONE }, 4.0)])).len() <= 1, "nor has a held bass");
    let groove = Track { kick: 0.8, bass: 0.15, pad: 0.1, hats: 0.08, ..Track::NONE };
    let found = beats(&play(&[(groove, 6.0)]));
    let kicks: Vec<usize> = (0..12).map(|kick| ((0.25 + kick as f32 * 0.5) * 30.0) as usize).collect();
    let timed = found.iter().filter(|beat| kicks.iter().any(|kick| kick.abs_diff(**beat) <= 2)).count();
    assert!((10..=13).contains(&found.len()) && timed + 1 >= found.len(), "{found:?}");
    let frantic = beats(&play(&[(Track { kicks_per_second: 8.0, kick: 0.8, bass: 0.2, pad: 0.15, hats: 0.1, ..Track::NONE }, 4.0)]));
    assert!((6..=12).contains(&frantic.len()) && frantic.windows(2).all(|pair| pair[1] - pair[0] >= 10), "{frantic:?}");

    let (mut detector, mut pulses) = (BeatDetector::new(), Vec::new());
    pulses.extend(play(&[(pad, 4.0), (groove, 3.0)]).iter().map(|frame| detector.update(frame, TICK)));
    let (quiet, loud) = (pulses[119].energy, pulses.last().unwrap().energy);
    let lift = largest(&pulses[120..].iter().map(|pulse| pulse.lift).collect::<Vec<_>>());
    assert!(loud > quiet + 0.25 && lift > 0.8, "a drop after a quiet passage: {quiet} to {loud}, a lift of {lift}");
}

/// A frame with a steady beat of 120 a minute and nothing struck in it.
fn steady() -> SpectrumFrame {
    let mut sound = SpectrumFrame { rms: 0.2, ..SpectrumFrame::QUIET };
    sound.layers.activity = 0.55;
    sound.layers.tempo = 120.0;
    sound.layers.confidence = 1.0;
    sound
}

#[test]
fn a_break_a_drop_and_other_instruments_are_told_once_each_and_loudness_alone_is_neither() {
    let (mut detector, mut sound) = (BeatDetector::new(), steady());
    sound.layers.beats = 0.5;
    sound.layers.kick = 1.0;
    let off = detector.update(&sound, TICK);
    sound.layers.beats = 1.0;
    let on = detector.update(&sound, 0.25);
    assert!(off.kick >= 0.85 && off.beat == 0.0 && on.beat == 1.0, "a kick off the beat moves the picture and leaves the beat: {off:?}, {on:?}");

    let (mut detector, mut changes, mut rig) = (BeatDetector::new(), Vec::new(), animator(of(BackgroundKind::Beams)));
    for i in 0..360 {
        sound.layers.beats = i as f32 / 15.0;
        sound.layers.kick = if i % 15 == 0 && !(210..300).contains(&i) { 1.0 } else { 0.0 };
        for (bin, band) in sound.bands.iter_mut().enumerate() {
            *band = if (bin < 24) == (i < 150) { 0.6 } else { 0.1 };
        }
        changes.extend(Some(detector.update(&sound, TICK).change).filter(|change| *change != Change::None));
        rig.advance(TICK, &sound);
        assert!(i != 205 || rig.beams().pattern() != Pattern::Fan, "other instruments give the beams another look before 32 beats");
    }
    assert_eq!(changes, [Change::Instrumentation, Change::Breakdown, Change::Drop]);

    let (mut crescendo, mut built) = (BeatDetector::new(), 0.0_f32);
    for tick in 0..240 {
        let mut rise = SpectrumFrame { bands: [0.08 + tick as f32 / 340.0; 48], ..steady() };
        rise.layers.activity = rise.bands[0];
        let pulse = crescendo.update(&rise, TICK);
        built = built.max(pulse.build);
        assert_eq!(pulse.change, Change::None, "at {tick}");
    }
    assert!(built > 0.55, "a sustained rise builds up: {built}");
    (0..90).for_each(|_| _ = crescendo.update(&SpectrumFrame::QUIET, TICK));
    let rested = crescendo.pulse();
    assert_eq!([rested.build, rested.groove, rested.texture], [0.0; 3], "a long silence forgets it");
}

// What each part of the music moves

#[test]
fn a_wide_sound_a_high_note_a_chord_and_a_hiss_each_move_their_own_part_of_the_picture() {
    let centred = *play(&[(Track { vocal: 0.2, ..Track::NONE }, 3.0)]).last().unwrap();
    let both = |kind: BackgroundKind, count: usize, change: &dyn Fn(usize, &mut SpectrumFrame), frame: SpectrumFrame| {
        let (mut plain, mut changed) = (animator(of(kind)), animator(of(kind)));
        for i in 0..count {
            let mut other = frame;
            change(i, &mut other);
            plain.advance(TICK, &frame);
            changed.advance(TICK, &other);
        }
        (plain, changed)
    };
    let wide = |_: usize, frame: &mut SpectrumFrame| frame.layers.width = 1.0;
    let (a, b) = both(BackgroundKind::Fluid, 90, &wide, centred);
    assert!(b.fluid().width() > 0.9 && a.fluid().body() == b.fluid().body(), "a wide sound moves the pools and not the ink");
    let (a, b) = both(BackgroundKind::Beams, 90, &wide, centred);
    assert!(b.beams().reach() > a.beams().reach() + 0.1 && a.beams().haze_fill() == b.beams().haze_fill(), "it opens the rig and not the haze");
    let (a, b) = both(BackgroundKind::Rain, 90, &wide, centred);
    assert!(b.rain().width() > 0.9 && a.rain().thump() == b.rain().thump(), "it lights the far lamps and not the near ones");

    let (a, b) = both(BackgroundKind::Rain, 120, &|_, frame| (frame.layers.high, frame.layers.edge) = (0.85, 0.9), steady());
    assert!(b.rain().amount() > a.rain().amount() + 0.04, "a hiss thickens the rain: {} and {}", a.rain().amount(), b.rain().amount());
    let struck = |i: usize, frame: &mut SpectrumFrame| {
        (frame.layers.harmony, frame.layers.snare) = (0.6, if i.is_multiple_of(10) { 0.8 } else { 0.0 });
    };
    let (a, b) = both(BackgroundKind::Highway, 120, &struck, steady());
    assert!(b.highway().level() > a.highway().level(), "a chord lights the street");
    assert!(b.highway().cars() != a.highway().cars(), "and a groove drives the traffic");
}

fn heads(animator: &BackgroundAnimator) -> [[f32; 4]; 8] {
    animator.beam_uniforms(1600.0, 1000.0).heads
}

/// How far the rig is from its own mirror image, on the truss and on the floor: in angles, light and colours.
fn lopsided(animator: &BackgroundAnimator) -> f32 {
    let (u, count) = (animator.beam_uniforms(1600.0, 1000.0), animator.configuration().beam_count);
    let mut worst = 0.0_f32;
    for (i, j) in (0..count).zip((0..count).rev()) {
        worst = worst.max((u.heads[i][0] + u.heads[j][0]).abs());
        (1..4).for_each(|k| worst = worst.max((u.heads[i][k] - u.heads[j][k]).abs()));
        (0..3).for_each(|k| worst = worst.max((u.tints[i][k] - u.tints[j][k]).abs()));
    }
    for pair in 0..BeamRig::floor_pairs(count) {
        let (l, r) = (u.floor_heads[2 * pair], u.floor_heads[2 * pair + 1]);
        worst = largest(&[worst, (l[0] + r[0] - 1.6).abs(), (l[1] + r[1]).abs(), (l[2] - r[2]).abs(), (l[3] - r[3]).abs()]);
        (0..4).for_each(|k| worst = worst.max((u.floor_tints[2 * pair][k] - u.floor_tints[2 * pair + 1][k]).abs()));
    }
    worst
}

#[test]
fn a_high_note_opens_the_inner_beams_and_leaves_the_bass_where_it_is() {
    let centred = *play(&[(Track { vocal: 0.2, ..Track::NONE }, 3.0)]).last().unwrap();
    for count in 4..=8 {
        let rig = |contour: f32, reactivity: f32| {
            let mut rig = animator(BackgroundConfiguration { reactivity, beam_count: count, ..of(BackgroundKind::Beams) });
            let mut note = centred;
            note.layers.contour = contour;
            show(&mut rig, &[note; 8], |_, _| ());
            rig
        };
        let (low, high, right) = (rig(-0.2, 1.0), rig(0.2, 1.0), count.div_ceil(2));
        assert!(heads(&high)[right][0] > heads(&low)[right][0] + 0.04 && heads(&high)[0] == heads(&low)[0], "{count} heads");
        assert!(lopsided(&high) < 0.0005 && lopsided(&low) < 0.0005, "{count} heads");
        assert!(high.beams().haze_fill() == low.beams().haze_fill() && high.beams().clock() == low.beams().clock());
        assert_eq!(heads(&rig(0.2, 0.0)), heads(&rig(-0.2, 0.0)), "with no reactivity a note moves nothing");
    }
}

#[test]
fn a_tune_bends_the_ink_and_a_voice_fills_it_within_a_third_of_a_second() {
    let octave = tones(&[(523.25, 0.25, 2.0), (1046.5, 0.25, 2.0), (523.25, 0.25, 2.0)], &mut Analyzer::new());
    let mut ink = animator(of(BackgroundKind::Fluid));
    let bend: Vec<f32> = octave.iter().map(|frame| { ink.advance(TICK, frame); ink.fluid().contour() }).collect();
    for (change, way) in [(60, 1.0), (120, -1.0)] {
        let (from, to) = (bend[change - 1], bend[change + 59]);
        let ticks = bend[change..].iter().take_while(|now| (**now - (from + to) / 2.0) * way < 0.0).count() + 1;
        assert!((to - from) * way > 0.05 && (3..=6).contains(&ticks), "from {from} to {to}, half of it in {ticks} ticks");
    }
    let entrance = play(&[(Track::NONE, 1.0), (Track { vocal: 0.3, ..Track::NONE }, 3.0), (Track::NONE, 2.0)]);
    for kind in [BackgroundKind::Beams, BackgroundKind::Fluid] {
        let mut animator = animator(of(kind));
        let filled: Vec<f32> = entrance
            .iter()
            .map(|frame| {
                animator.advance(TICK, frame);
                if kind == BackgroundKind::Beams { animator.beams().haze_fill() } else { animator.fluid().body() }
            })
            .collect();
        let half = largest(&filled) / 2.0;
        let ticks = filled.iter().position(|now| *now >= half).unwrap() - 29;
        assert!(half > 0.1 && (3..=10).contains(&ticks), "{kind:?}: half of {} after {ticks} ticks", 2.0 * half);
        assert!(filled[149] < 0.04, "{kind:?}: a second after the voice {} of it is left", filled[149]);
    }
}

// Beams

#[test]
fn the_bass_plays_the_outer_beams_and_the_hats_and_snares_the_inner_ones() {
    // Per head: how far it swung, and its light on average.
    let run = |track: Track, punch: f32| {
        let mut rig = animator(BackgroundConfiguration { punch, beam_count: 8, ..of(BackgroundKind::Beams) });
        let (mut swing, mut light, mut haze) = ([0.0_f32; 8], [0.0_f32; 8], 0.0);
        show(&mut rig, &play(&[(track, 6.0)]), |rig, i| {
            if i >= 60 {
                for (head, now) in heads(rig).iter().enumerate() {
                    swing[head] = swing[head].max(rig.beams().swing_springs()[head].position.abs());
                    light[head] += now[1] / 240.0;
                }
                haze += rig.beam_uniforms(1600.0, 1000.0).motion[1] / 240.0;
            }
        });
        let of = |values: [f32; 8]| [(values[0] + values[7]) / 2.0, (values[3] + values[4]) / 2.0];
        (of(swing), of(light), haze)
    };
    let (thud, soft) = (Track { kick: 0.9, bass: 0.15, pad: 0.1, ..Track::NONE }, Track { pad: 0.1, ..Track::NONE });
    let ([outer, inner], [lit, dim], kicked) = run(thud, 1.0);
    assert!(outer > 3.0 * inner && outer > 0.03, "a kick swings the outer beams by {outer}, the inner by {inner}");
    assert!(lit > 1.4 * dim, "the bass lights the outer beams: {lit}, {dim}");
    let ([outer, inner], ..) = run(Track { snare: 0.45, ..soft }, 1.0);
    assert!(inner > 2.0 * outer && inner > 0.015, "a snare flicks the inner beams by {inner}, the outer by {outer}");
    let (_, [outer, inner], hissed) = run(Track { hats: 0.12, ..soft }, 1.0);
    assert!(inner > 1.4 * outer, "the hats light the inner beams: {inner}, {outer}");
    let (.., sung) = run(Track { pad: 0.05, vocal: 0.3, ..Track::NONE }, 1.0);
    assert!(sung > 0.15 && sung > 2.0 * hissed && sung > 2.0 * kicked, "a voice fills the haze: {sung}, {hissed}, {kicked}");
    let (swing, ..) = run(thud, 0.0);
    assert!(largest(&swing) < 0.002, "with Bass punch at 0 nothing swings: {swing:?}");
}

#[test]
fn through_a_whole_song_no_beam_jumps_the_sweeps_keep_the_beat_and_the_rig_stays_its_own_mirror_image() {
    let calm = Track { pad: 0.1, vocal: 0.2, ..Track::NONE };
    let begins = [(Track { vocal: 0.15, pad: 0.08, ..calm }, 4.0), (Track { hats: 0.1, vocal: 0.15, pad: 0.12, ..calm }, 4.0)];
    let song = [begins[0], begins[1], (FULL, 10.0), (calm, 4.0), (FULL, 6.0), (Track::NONE, 5.0)];
    let frames = play(&song);
    let mut rig = animator(BackgroundConfiguration { beam_count: 8, ..of(BackgroundKind::Beams) });
    let (mut before, mut turned, mut last, mut crooked) = (heads(&rig), 0.0_f32, 0.0_f32, 0.0_f32);
    let (mut off, mut drop, mut still, mut held) = (Vec::new(), [0.0_f32; 3], [0.0_f32; 3], [f32::MAX; 3]);
    show(&mut rig, &frames, |rig, i| {
        let now = heads(rig);
        let step = largest(&now.iter().zip(&before).map(|(now, before)| (now[0] - before[0]).abs()).collect::<Vec<_>>());
        turned = turned.max(step);
        if i >= frames.len() - 30 {
            last = last.max(step);
        }
        before = now;
        crooked = crooked.max(lopsided(rig));
        let floor = rig.beam_uniforms(1600.0, 1000.0).floor_heads;
        for pair in 0..3 {
            let light = floor[2 * pair][3];
            match i / 30 {
                8..11 => drop[pair] = drop[pair].max(light),
                20..22 => still[pair] = still[pair].max(light),
                26..28 => held[pair] = held[pair].min(light),
                _ => {}
            }
        }
        if rig.pulse().kick > 0.3 && i > 300 && i < 540 {
            off.push((rig.beams().clock() - rig.beams().clock().round()).abs());
        }
    });
    assert!(turned < 0.09 && last < 0.002, "{turned} at most from one picture to the next, {last} in the last second of silence");
    assert!(rig.beams().swing_springs().iter().all(|swing| swing.position.abs() < 0.003) && heads(&rig).iter().all(|head| head[1] < 0.15));
    assert!(off.len() >= 10 && off.iter().filter(|off| **off < 0.15).count() * 10 >= off.len() * 8, "kicks off the sweeps' clock by {off:?}");
    assert!(drop.iter().all(|light| *light > 0.3), "a drop lights every lamp on the floor: {drop:?}");
    assert!(held[0] > 0.15, "the corners stay lit through a loud passage: {held:?}");
    assert!(still.iter().all(|light| *light < 0.03), "a breakdown puts them out: {still:?}");
    for count in [5, 6] {
        let mut odd = animator(BackgroundConfiguration { beam_count: count, ..of(BackgroundKind::Beams) });
        show(&mut odd, &play(&[(FULL, 8.0)]), |rig, _| crooked = crooked.max(lopsided(rig)));
    }
    assert!(crooked < 0.002, "{crooked} from its own mirror image");
    for pattern in [Pattern::Fan, Pattern::Wave, Pattern::Scissors, Pattern::Converge] {
        for (count, step) in (1..=8).flat_map(|count| (0..64).map(move |step| (count, step))) {
            for i in 0..count {
                let aim = |head: usize| BeamRig::aim(pattern, head, count, step as f32 * 0.37, 8.0, 1.0);
                assert!((aim(i) + aim(count - 1 - i)).abs() < 0.0005, "{pattern:?}, head {i} of {count}");
            }
        }
    }
}

/// The strobe is asked for in Settings. Its beat is the song's, not the kicks': here every fourth kick is missed
/// and a stray one follows half a beat later.
#[test]
fn the_strobe_keeps_the_beat_through_missed_and_stray_kicks_and_stops_with_the_drums() {
    let configuration = BackgroundConfiguration { strobe: true, ..of(BackgroundKind::Beams) };
    // The 60 Hz pictures it flashed on, and how far off the beat.
    let run = |tempo: f32, seconds: usize, drums_until: usize, energy: f32| {
        let (mut rig, mut flashed) = (BeamRig::default(), Vec::new());
        let (mut last_beat, mut missed, mut since_kick) = (-1, false, 100);
        for frame in 0..30 * seconds {
            let beats = frame as f32 * tempo / 60.0 / 30.0;
            let (beat, mut kick) = (beats as i32, 0.0);
            if frame / 30 < drums_until {
                if beat != last_beat {
                    missed = beat % 4 == 3;
                    kick = if missed { 0.0 } else { 0.9 };
                } else if missed && beats.fract() >= 0.5 && since_kick > 11 {
                    kick = 0.8;
                }
            }
            last_beat = beat;
            since_kick = if kick > 0.0 { 0 } else { since_kick + 1 };
            rig.receive(&Pulse { energy, tempo, confidence: 0.9, beats, kick, beat: kick, ..Pulse::default() }, &configuration);
            for half in 0..2 {
                let before = rig.flashes();
                rig.step(TICK / 2.0, &configuration, 1.0, [0.0; 4]);
                if rig.flashes() > before {
                    let phase = (frame as f32 + (half + 1) as f32 / 2.0) * tempo / 60.0 / 30.0;
                    flashed.push((frame * 2 + half, (phase - phase.round()).abs()));
                }
            }
        }
        flashed
    };
    let settled = |flashed: &[(usize, f32)]| flashed.iter().copied().filter(|(picture, _)| *picture >= 240).collect::<Vec<_>>();
    let apart = |flashed: &[(usize, f32)]| flashed.windows(2).map(|pair| pair[1].0 - pair[0].0).collect::<Vec<_>>();
    let steady = settled(&run(120.0, 20, usize::MAX, 0.8));
    assert!(steady.len() > 30 && apart(&steady).iter().all(|gap| (28..=32).contains(gap)), "{:?}", apart(&steady));
    assert!(steady.iter().all(|(_, off)| *off < 0.15), "{steady:?}");
    let fast = apart(&settled(&run(172.0, 20, usize::MAX, 0.8)));
    assert!(fast.len() >= 20 && fast.iter().all(|gap| (40..=44).contains(gap)), "every other beat above 165 a minute: {fast:?}");
    let last = run(120.0, 12, 6, 0.8).last().unwrap().0;
    assert!(last > 300 && last <= 440, "it stopped {last} pictures in, the drums at 360");
    assert!(run(120.0, 8, usize::MAX, 0.2).is_empty(), "a quiet passage has none");
}

// Rain and Highway

#[test]
fn it_rains_harder_on_a_loud_song_and_lightning_waits_to_be_asked_for() {
    let after = |track: Track| {
        let mut rain = animator(of(BackgroundKind::Rain));
        show(&mut rain, &play(&[(track, 6.0)]), |_, _| ());
        rain
    };
    let (soft, loud) = (after(QUIET), after(GROOVE));
    assert!(loud.rain().amount() > soft.rain().amount() + 0.2 && loud.rain().running() > 1.5 * soft.rain().running());

    // The frames lightning struck on.
    let storm = |strobe: bool, frames: &[SpectrumFrame]| {
        let mut rain = animator(BackgroundConfiguration { strobe, ..of(BackgroundKind::Rain) });
        let mut strikes = Vec::new();
        for (i, frame) in frames.iter().enumerate() {
            let before = rain.rain().strikes();
            rain.advance(TICK, frame);
            if rain.rain().strikes() > before {
                strikes.push(i);
            }
        }
        strikes
    };
    let rising = play(&[(QUIET, 4.0), (GROOVE, 8.0)]);
    assert!(storm(false, &rising).is_empty(), "nobody asked for it");
    let strikes = storm(true, &rising);
    let calm = storm(true, &play(&[(Track { pad: 0.1, vocal: 0.15, ..Track::NONE }, 90.0)]));
    assert!(strikes.first().is_some_and(|first| *first >= 120), "it strikes as the song steps up: {strikes:?}");
    assert!((4..=10).contains(&calm.len()), "a song without drums has its storm: {calm:?}");
    for pair in strikes.windows(2).chain(calm.windows(2)) {
        assert!(pair[1] - pair[0] >= (RainMotion::STRIKE_INTERVAL * 30.0) as usize, "{pair:?}");
    }
    assert!(storm(true, &[SpectrumFrame::QUIET; 900]).is_empty(), "silence has no storm");
}

#[test]
fn traffic_follows_the_song_and_nobody_drives_into_the_car_ahead() {
    let mut roads = [QUIET, GROOVE].map(|track| (animator(of(BackgroundKind::Highway)), play(&[(track, 6.0)])));
    let [soft, loud] = roads.each_mut().map(|(road, frames)| {
        let start = *road.highway().cars();
        let (mut nearest, mut lit, mut dark, mut brake) = (f32::MAX, 0.0_f32, 1.0_f32, 0.0_f32);
        show(road, frames, |road, _| {
            let cars = road.highway().cars();
            for (i, a) in cars.iter().enumerate() {
                for b in &cars[i + 1..] {
                    if a[1] == b[1] {
                        nearest = nearest.min((a[0] - b[0]).abs());
                    }
                }
            }
            (lit, dark) = (lit.max(road.highway().beacon()), dark.min(road.highway().beacon()));
            brake = brake.max(road.highway().brake());
        });
        assert!(nearest >= HighwayMotion::HEADWAY * 0.99, "two cars were {nearest} apart");
        assert!(lit > 0.9 && dark < 0.1, "the masts' lamps blink: {dark} to {lit}");
        // Those that came round again are left out.
        let travelled: f32 = road.highway().cars().iter().zip(&start).map(|(now, then)| (now[0] - then[0]).abs()).filter(|way| *way < 2.0).sum();
        (travelled, brake)
    });
    assert!(loud.0 > 1.5 * soft.0, "{} in a quiet song and {} in a loud one", soft.0, loud.0);
    assert!(loud.1 > 1.5 && soft.1 < 1.1, "a kick lights the tail lamps: {}, {}", soft.1, loud.1);
}

// Coming to rest

#[test]
fn a_pause_lets_everything_glide_to_a_stop_and_a_song_that_goes_on_picks_it_up() {
    let frames = play(&[(Track { kick: 0.95, bass: 0.5, pad: 0.3, hats: 0.3, snare: 0.4, vocal: 0.4, ..Track::NONE }, 4.0)]);
    let steps = (BackgroundAnimator::WIND_DOWN * 60.0).ceil() as usize + 1;
    for kind in KINDS {
        // What moves by itself in each, as one number that only ever grows.
        let travelled = |animator: &BackgroundAnimator| match kind {
            BackgroundKind::Fluid => animator.fluid().flow(),
            BackgroundKind::Beams => animator.beams().clock() + animator.beams().haze(),
            BackgroundKind::Rain => animator.rain().running() + animator.rain().clock(),
            _ => animator.highway().cars().iter().map(|car| car[0].abs()).sum::<f32>() + animator.rain().clock(),
        };
        let mut animator = animator(BackgroundConfiguration { strobe: true, ..of(kind) });
        let (mut before, mut playing) = (0.0, 0.0);
        show(&mut animator, &frames, |animator, _| {
            playing = (travelled(animator) - before).abs();
            before = travelled(animator);
        });
        assert!(animator.momentum() == 1.0 && !animator.is_at_rest() && playing > 0.0, "{kind:?}");
        let flashed = |animator: &BackgroundAnimator| (animator.rain().strikes(), animator.beams().flashes());
        let (flashes, mut moved, mut momentum) = (flashed(&animator), Vec::new(), 1.0);
        for step in 0..steps {
            let before = travelled(&animator);
            animator.coast(1.0 / 60.0);
            moved.push((travelled(&animator) - before).abs());
            assert!(animator.momentum() <= momentum && animator.is_at_rest() == (step == steps - 1), "{kind:?}, step {step} of {steps}");
            momentum = animator.momentum();
        }
        let halfway = moved[(BackgroundAnimator::GLIDE * 30.0) as usize];
        assert!(moved[0] > 0.9 * playing, "{kind:?} jolts: {} on the first picture, {playing} before", moved[0]);
        assert!(halfway < 0.6 * moved[0] && halfway > 0.02 * moved[0], "{kind:?}: {halfway} of {} halfway", moved[0]);
        assert!(*moved.last().unwrap() == 0.0 && momentum == 0.0, "{kind:?} is still moving at the end");
        assert!(flashed(&animator) == flashes && animator.beams().flash() < 0.001 && animator.rain().flash() < 0.001, "{kind:?}");

        for (i, frame) in frames[..30].iter().enumerate() {
            animator.advance(TICK, frame);
            assert!(!animator.is_at_rest() && animator.momentum() > if i < 14 { 0.15 } else { 0.9 }, "{kind:?}, {i} frames on");
        }
        assert_eq!(animator.momentum(), 1.0, "{kind:?}");
        // Paused again before all its pace was back: it glides from what there was.
        animator.coast(1.0);
        animator.step(0.05);
        let regained = animator.momentum();
        animator.coast(1.0 / 60.0);
        assert!(animator.momentum() <= regained && animator.momentum() > 0.9 * regained, "{kind:?}");
    }
}

#[test]
fn colours_cross_over_while_a_song_plays_and_are_there_at_once_when_it_does_not() {
    let (warm, cold) = (of(BackgroundKind::Fluid), BackgroundConfiguration { colors: vec![[0.1, 0.4, 0.8]; 5], ..of(BackgroundKind::Fluid) });
    let mut ink = animator(warm);
    let before = *ink.colors();
    ink.configure(cold.clone(), true);
    assert_eq!(*ink.colors(), before, "it begins where it was");
    ink.step(BackgroundAnimator::ANALYSIS_INTERVAL);
    (0..24).for_each(|_| ink.step(TICK));
    let midway = *ink.colors();
    (0..30).for_each(|_| ink.step(TICK));
    let there = |now: &[[f32; 3]; 5]| now.iter().all(|color| color.iter().zip(cold.colors[0]).all(|(part, cold)| (part - cold).abs() < 1e-6));
    assert!(midway != before && !there(&midway) && there(ink.colors()), "{midway:?}, {:?}", ink.colors());
    let mut still = animator(of(BackgroundKind::Fluid));
    still.configure(cold.clone(), true);
    assert!(still.settle() && there(still.colors()) && !still.settle());
}

// The phrase that comes back

/// A verse, a chorus and both again, each a tune of six seconds.
fn song() -> Vec<SpectrumFrame> {
    let part = |notes: [f32; 12], level: f32| notes.map(|note| (note, level, 0.5));
    let (soft, loud) = (part(VERSE, 0.026), part(HOOK, 0.32));
    tones(&[soft, loud, soft, loud].concat(), &mut Analyzer::new())
}

#[test]
fn a_phrase_that_comes_back_brings_its_own_pose_and_colours_with_it() {
    let song = song();
    for kind in KINDS {
        let mut animator = animator(of(kind));
        let mut at = Vec::new();
        for frame in &song {
            animator.receive(frame);
            animator.step(TICK / 2.0);
            animator.step(TICK / 2.0);
            at.push(animator.motif());
        }
        // The end of each part: where it points, and how sure it is.
        let [verse, chorus, again, back] = [179, 359, 539, 719].map(|i: usize| at[i]);
        let way = |a: [f32; 4], b: [f32; 4]| (a[0] * b[0] + a[1] * b[1]) / (a[0].hypot(a[1]) * b[0].hypot(b[1]));
        assert!(way(verse, again) > 0.98 && way(chorus, back) > 0.98, "{kind:?}: {verse:?}, {again:?}; {chorus:?}, {back:?}");
        assert!(way(verse, chorus) < 0.9, "{kind:?}: the two parts are told apart by it");
        assert!(again[2] > verse[2] + 0.2 && again[3] < -0.3 && back[3] > 0.3, "{kind:?}: {again:?} in the verse, {back:?} in the chorus");
        // Nothing jumps with it.
        let step = at.windows(2).flat_map(|pair| (0..4).map(move |i| (pair[1][i] - pair[0][i]).abs())).fold(0.0, f32::max);
        assert!(step < 0.07, "{kind:?}: by {step} from one frame to the next");

        (0..160).for_each(|_| animator.coast(1.0 / 60.0));
        let still = animator.motif();
        animator.coast(TICK);
        assert_eq!(animator.motif(), still, "{kind:?}: a paused picture stands still");
        animator.receive(&SpectrumFrame { cut: true, ..SpectrumFrame::QUIET });
        assert_eq!(animator.motif(), [0.0; 4], "{kind:?}: another song begins without it");
    }
}

#[test]
fn a_phrase_turns_the_colours_and_not_with_reactivity_at_nought() {
    let theme = MusicalTheme { motif: 4, lag_blocks: 36, section: Section::Chorus };
    let mut frame = steady();
    frame.layers.theme = theme;
    let after = |reactivity: f32| {
        let mut ink = animator(BackgroundConfiguration { reactivity, ..of(BackgroundKind::Fluid) });
        (0..90).for_each(|_| ink.advance(TICK, &frame));
        ink
    };
    let (deaf, hearing) = (after(0.0), after(1.0));
    let blue = [0.1, 0.2, 0.9];
    assert!(deaf.motif() == [0.0; 4] && deaf.theme_tint(blue) == blue, "{:?}", deaf.motif());
    let tint = hearing.theme_tint(blue);
    assert!(hearing.motif()[2] > 0.8 && tint[0] > blue[0] + 0.2 && tint[2] < blue[2] - 0.2, "{tint:?}");
    assert!(tint.iter().all(|part| (0.0..=1.0).contains(part)));
}
