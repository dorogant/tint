//! The six designs, drawn on nothing and looked at.

use super::*;
use crate::backdrop::pane::decoded;
use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use tint_song::relief::Relief;

/// The window in pixels, and the slot in it: a point is a pixel and a half wide.
const WINDOW: [u32; 2] = [1100, 180];
const RECT: [f32; 4] = [70.0, 60.0, 960.0, 69.0];
const UNIT: f32 = 1.5;
const LENGTH: f64 = 240_000.0;
const COVER: [u32; 4] = [0x2050d0, 0x7040c0, 0xd03080, 0xe07030];
/// How tall the hills are on Ridge where nobody has heard the song, in points. What was loud stands over them.
const HILLS: std::ops::Range<f32> = 3.0..17.0;

type Picture = Vec<[f32; 4]>;

/// A window with one line in it.
struct Desk {
    lines: Playheads,
    card: Card,
    relief: SharedRelief,
    of: Of,
    /// Where the caret is, 0 to 1, and whether the song plays.
    share: Option<f32>,
    alive: bool,
    linear: bool,
}

impl Desk {
    /// None without a graphics chip.
    fn new(design: Playhead, relief: Relief) -> Option<Desk> {
        Desk::opens(Of::Song(design), relief)
    }

    fn opens(of: Of, relief: Relief) -> Option<Desk> {
        let gpu = Gpu::test_headless()?;
        let device = Renderer::new(&gpu.device, OFFSCREEN_FORMAT).device_key();
        let fit = gpu::Fit { device, formats: [OFFSCREEN_FORMAT; 2], linear: false };
        let card = Card { device: gpu.device.clone(), queue: gpu.queue.clone(), cache: None, fit };
        let mut lines = Playheads::new(&card);
        lines.ready(of);
        let shared = SharedRelief::default();
        shared.open(Some("a".into()), relief);
        Some(Desk { lines, card, relief: shared, of, share: Some(0.5), alive: false, linear: false })
    }

    /// Goes on by so many seconds. True while it still moves.
    fn go(&mut self, step: f32, still: bool, heard: &[SpectrumFrame]) -> bool {
        let [x, y, w, _] = RECT;
        let mark = mark(self.of.design().unwrap_or(Playhead::Ridge));
        let top = y + (mark.middle - mark.tall / 2.0) * UNIT;
        let caret = self.share.map(|share| [x + share * w - THIN / 2.0 * UNIT, top, THIN * UNIT, mark.tall * UNIT]);
        let song = Song { relief: &self.relief, uri: Some("a"), length_ms: LENGTH, caret, heard, alive: self.alive, palette: COVER, step, still };
        let line = Line { rect: RECT, unit: UNIT, of: self.of };
        let Desk { lines, card, linear, .. } = self;
        card.clone().handing(|encoder| {
            let mut work = Work { device: &card.device, queue: &card.queue, encoder, cache: None };
            lines.prepare(&mut work, Window { size: WINDOW, scale: UNIT }, *linear, &[line], &song)
        })
    }

    /// A picture of it on nothing, premultiplied.
    fn look(&self) -> Picture {
        let device = &self.card.device;
        let off = Offscreen::new(device, WINDOW[0], WINDOW[1]);
        self.card.handing(|encoder| {
            self.lines.draw(&mut gpu::begin(encoder, &off.view, g::LoadOp::Clear(g::Color::TRANSPARENT)), OFFSCREEN_FORMAT, [0.0; 2], 0);
            off.copy(encoder);
        });
        off.read(device).as_chunks::<4>().0.iter().map(|pixel| pixel.map(|channel| f32::from(channel) / 255.0)).collect()
    }

    /// Both.
    fn draw(&mut self, step: f32, still: bool, heard: &[SpectrumFrame]) -> (Picture, bool) {
        let moving = self.go(step, still, heard);
        (self.look(), moving)
    }

    /// What there is to see after so many pictures of a song that plays and sounds like this.
    fn play(&mut self, frame: &SpectrumFrame, pictures: usize) -> Picture {
        self.alive = true;
        for _ in 0..pictures {
            self.go(1.0 / 60.0, false, std::slice::from_ref(frame));
        }
        self.look()
    }

    /// How many pictures it takes to come to rest, and the last of them.
    fn settle(&mut self) -> (usize, Picture) {
        let pictures = (0..600).position(|_| !self.go(1.0 / 60.0, false, &[]));
        (pictures.unwrap_or_else(|| panic!("{:?} never comes to rest", self.of)), self.look())
    }
}

/// As loud as `loud` says, 0 to 1 of the loudest, where it is known.
fn song(loud: impl Fn(f32) -> Option<f32>) -> Relief {
    Relief::of(|step| loud(step as f32 / STEPS as f32).map(|loud| [-12.0, -14.0, -30.0].map(|level| level + 20.0 * loud.log10())))
}

/// What the analyzer hears of all of the music at this loudness.
fn sound(loud: f32) -> SpectrumFrame {
    let mut frame = SpectrumFrame::QUIET;
    (frame.levels, frame.bands) = ([loud; BANDS], [loud; BANDS]);
    (frame.layers.bass, frame.layers.mid) = (loud, loud);
    for (at, hertz) in [220.0, 660.0, 1760.0].into_iter().enumerate() {
        (frame.partials.frequency[at], frame.partials.amplitude[at]) = (hertz, 0.3 * loud);
    }
    frame
}

fn kick(loud: f32) -> SpectrumFrame {
    let mut frame = sound(loud);
    frame.layers.kick = 1.0;
    frame
}

fn at(picture: &[[f32; 4]], x: f32, y: f32) -> [f32; 4] {
    picture[y as usize * WINDOW[0] as usize + x as usize]
}

/// `share` of the way along the line and so many points over its thin line.
fn over(picture: &[[f32; 4]], design: Playhead, share: f32, up: f32) -> [f32; 4] {
    let foot = if matches!(design, Playhead::Sand | Playhead::Ridge) { FOOT } else { MIDDLE };
    at(picture, RECT[0] + share * RECT[2], RECT[1] + (foot - up) * UNIT)
}

/// How many points over the foot of Ridge there is more than `least` of something, `share` of the way along the line.
fn reaches(picture: &[[f32; 4]], share: f32, least: f32) -> f32 {
    let (x, foot) = (RECT[0] + share * RECT[2], RECT[1] + FOOT * UNIT);
    (2..60).take_while(|up| at(picture, x, foot - *up as f32)[3] > least).count() as f32 / UNIT
}

/// The same for anything at all. Up to ten points from the caret that is its light.
fn stands(picture: &[[f32; 4]], share: f32) -> f32 {
    reaches(picture, share, 0.1)
}

/// How far a pixel is from grey, and how much light it gives.
fn colour([r, g, b, _]: [f32; 4]) -> f32 {
    r.max(g).max(b) - r.min(g).min(b)
}

fn light([r, g, b, _]: [f32; 4]) -> f32 {
    (r + g + b) / 3.0
}

/// How much light a part of the line gives, between two shares of the way along it and all over its slot's height.
fn shines(picture: &[[f32; 4]], from: f32, to: f32) -> f32 {
    let [x, y, w, h] = RECT;
    let columns = (x + from * w) as u32..(x + to * w) as u32;
    let rows = y as u32..(y + h) as u32;
    let many = columns.len() * rows.len();
    rows.flat_map(|y| columns.clone().map(move |x| (x, y))).map(|(x, y)| light(at(picture, x as f32, y as f32))).sum::<f32>() / many as f32 * 1000.0
}

/// The most by which two pictures differ anywhere.
fn apart(one: &[[f32; 4]], other: &[[f32; 4]]) -> f32 {
    one.as_flattened().iter().zip(other.as_flattened()).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

#[test]
fn every_design_tells_what_was_played_from_what_comes() {
    for &design in Playhead::ALL {
        let Some(mut desk) = Desk::new(design, song(|_| Some(0.8))) else { return };
        let (pictures, paused) = desk.settle();
        assert_eq!(pictures, 0, "what a page opens with is there at once: {design:?}");
        let playing = desk.play(&sound(0.7), 30);
        for (picture, when) in [(&paused, "paused"), (&playing, "playing")] {
            let (before, after) = (shines(picture, 0.05, 0.45), shines(picture, 0.80, 0.95));
            // What comes out of the prism goes on to where the song ends.
            let more = if design == Playhead::Prism && when == "playing" { 1.1 } else { 1.6 };
            assert!(before > more * after && after > 0.5, "{design:?} {when}: {before} before the caret and {after} after it");
        }
        // Nothing but a little light before the song, and nothing after it.
        assert!([-0.02, 1.005].iter().all(|share| over(&paused, design, *share, 0.0)[3] < 0.02), "{design:?}");
    }
}

#[test]
fn every_design_marks_the_place_of_the_song() {
    for &design in Playhead::ALL {
        // Nothing is known of the song, and so nothing stands round the caret.
        let Some(mut desk) = Desk::new(design, Relief::default()) else { return };
        for (alive, share) in [(false, 0.5), (true, 0.25)] {
            (desk.alive, desk.share) = (alive, Some(share));
            let (picture, _) = desk.draw(0.016, false, &[]);
            let middle = RECT[0] + share * RECT[2];
            let mark = mark(design);
            let row = RECT[1] + (mark.middle - 0.36 * mark.tall) * UNIT;
            let there: Vec<f32> = (75..1000).map(|x| x as f32).filter(|x| {
                let [r, g, b, a] = at(&picture, *x, row);
                match design {
                    // Glass, which darkens the window a little, and metal, where it stands over the line.
                    Playhead::Prism => a > 0.17,
                    Playhead::Mercury => a > 0.97,
                    _ => r.min(g).min(b) > 0.97,
                }
            }).collect();
            let wide = match design {
                Playhead::Prism => 8..=16,
                Playhead::Mercury => 8..=16,
                // A slim white line, to the pixel.
                _ => 2..=2,
            };
            assert!(wide.contains(&there.len()) && there[there.len() - 1] - there[0] == there.len() as f32 - 1.0, "{design:?}: {there:?}");
            // The thread that runs into the drop makes it a little wider on that side.
            let off = if design == Playhead::Mercury { 1.5 } else { 0.5 };
            assert!(((there[0] + there[there.len() - 1] + 1.0) / 2.0 - middle).abs() <= off, "{design:?}: {there:?} round {middle}");
        }
    }
}

#[test]
fn the_light_of_every_design_ends_before_its_picture_does() {
    let [x, y, w, h] = RECT;
    let (left, right) = ((x - REACH * UNIT) as u32, (x + w + REACH * UNIT) as u32);
    let (top, bottom) = ((y - 20.0 * UNIT) as u32, (y + h + 20.0 * UNIT) as u32);
    for &design in Playhead::ALL {
        let Some(mut desk) = Desk::new(design, song(|_| Some(1.0))) else { return };
        for share in [Some(0.0), Some(0.013), Some(0.5), Some(1.0), None] {
            desk.share = share;
            let picture = desk.play(&kick(1.0), 20);
            let rim = (left..right).flat_map(|x| [(x, top), (x, bottom - 1)]).chain((top..bottom).flat_map(|y| [(left, y), (right - 1, y)]));
            let most = rim.map(|(x, y)| at(&picture, x as f32, y as f32)[3]).fold(0.0, f32::max);
            assert!(most < 0.009, "{most} of {design:?} is cut off with the caret at {share:?}");
            // Round the caret there is light, and without one there is none.
            let mark = mark(design);
            let beside = at(&picture, share.unwrap_or(0.5) * w + x + 1.5 * UNIT, y + (mark.middle - mark.tall / 2.0 - 1.0) * UNIT)[3];
            assert_eq!(beside > 0.02, share.is_some(), "{beside} of {design:?} with the caret at {share:?}");
        }
    }
}

#[test]
fn a_paused_song_lies_still_and_nothing_moves_where_motion_is_off() {
    let known = |design| (design, song(|_| Some(0.8)));
    for (design, relief) in Playhead::ALL.iter().copied().map(known).chain([(Playhead::Ridge, Relief::default())]) {
        let Some(mut desk) = Desk::new(design, relief) else { return };
        let playing = desk.play(&kick(0.8), 40);
        desk.alive = false;
        let (pictures, first) = desk.settle();
        assert!((20..300).contains(&pictures), "{design:?} takes {pictures} pictures");
        assert!(apart(&playing, &first) > 0.1, "{design:?} shows nothing of what sounds");
        let (second, moving) = desk.draw(3.0, false, &[]);
        assert!(!moving && apart(&first, &second) == 0.0, "{design:?} moves on while it is paused");
        // A song plays, and nothing is to move.
        desk.alive = true;
        let (first, moving) = desk.draw(0.016, true, &[kick(1.0)]);
        let (second, _) = desk.draw(0.5, true, &[sound(0.3)]);
        assert!(!moving && apart(&first, &second) == 0.0, "{design:?} moves with motion off");
    }
}

#[test]
fn a_window_that_blends_in_linear_light_gets_the_same_colours() {
    for &design in Playhead::ALL {
        let Some(mut desk) = Desk::new(design, song(|_| Some(1.0))) else { return };
        let (shown, _) = desk.draw(0.016, false, &[]);
        desk.linear = true;
        let (linear, _) = desk.draw(0.016, false, &[]);
        for (shown, linear) in shown.iter().zip(&linear).filter(|(shown, _)| shown[3] > 0.5) {
            let hides = shown[3];
            assert_eq!(hides, linear[3]);
            for (shown, linear) in shown.iter().zip(linear).take(3) {
                let wanted = decoded((shown / hides).min(1.0)) * hides;
                assert!((wanted - linear).abs() < 0.02, "{wanted} and {linear} in {design:?}");
            }
        }
    }
}

#[test]
fn a_design_that_is_chosen_comes_in_over_the_last_one() {
    let Some(mut desk) = Desk::new(Playhead::Dots, song(|_| Some(0.8))) else { return };
    let (_, dots) = desk.settle();
    for design in [Playhead::Ridge, Playhead::String, Playhead::Sand, Playhead::Dots] {
        desk.of = Of::Song(design);
        let (mut pictures, mut waits) = (0, true);
        while waits {
            let (picture, moving) = desk.draw(1.0 / 60.0, false, &[]);
            let caret = over(&picture, design, 0.5, 1.0);
            assert!(caret.iter().all(|channel| *channel > 0.87), "the caret goes dim on the way to {design:?}: {caret:?}");
            (pictures, waits) = (pictures + 1, moving);
            assert!(pictures < 200, "{design:?} doesn't come");
        }
        assert!(pictures > 10, "{design:?} was there with a jump, in {pictures}");
        let Some(mut fresh) = Desk::new(design, song(|_| Some(0.8))) else { return };
        let (one, other) = (desk.settle().1, fresh.settle().1);
        // Sand that was poured while the song played lies there, and here nothing plays.
        assert!(apart(&one, &other) < 0.02, "{design:?} isn't the same as in a window that opens with it");
    }
    assert!(apart(&dots, &desk.settle().1) == 0.0);
    // With motion off it is there with the first picture, once its shader is.
    desk.of = Of::Song(Playhead::Ridge);
    assert!(!desk.draw(0.016, true, &[]).1);
    assert!(stands(&desk.draw(0.016, true, &[]).0, 0.3) > 15.0);
}

#[test]
fn what_was_known_of_the_last_song_is_gone_after_another_design() {
    let Some(mut desk) = Desk::new(Playhead::Ridge, song(|_| Some(1.0))) else { return };
    assert!(stands(&desk.settle().1, 0.3) > 20.0);
    desk.of = Of::Song(Playhead::Dots);
    desk.settle();
    // Another song plays by the time Ridge is there again, and nobody has heard that yet.
    desk.relief.open(Some("a".into()), Relief::default());
    desk.of = Of::Song(Playhead::Ridge);
    let (_, picture) = desk.settle();
    assert!([0.3, 0.8].iter().all(|share| HILLS.contains(&stands(&picture, *share))));
}

/// Where the visualizer's strip is the line.
#[test]
fn on_another_line_there_is_the_caret_and_its_light_alone() {
    let Some(mut desk) = Desk::opens(Of::Caret, song(|_| Some(1.0))) else { return };
    let (picture, moving) = desk.draw(0.016, false, &[]);
    assert!(!moving);
    let [x, y, w, _] = RECT;
    let (middle, half) = (x + 0.5 * w, y + 19.5 * UNIT);
    let there = |across: f32, up: f32| at(&picture, middle + across * UNIT, half - up * UNIT)[3];
    assert!(there(0.0, 0.0) > 0.99 && there(0.0, 14.0) > 0.99 && there(0.0, 24.0) < 0.01);
    let light = [2.0, 4.0, 6.0, 9.0].map(|across| there(across, 0.0));
    assert!((0.05..0.2).contains(&light[0]) && light.is_sorted_by(|near, far| near > far || *far == 0.0) && light[3] < 0.005, "{light:?}");
    let elsewhere = (0..WINDOW[0]).filter(|column| (*column as f32 - middle).abs() > 10.0 * UNIT);
    let most = elsewhere.flat_map(|column| (0..WINDOW[1]).map(move |line| (column, line))).map(|(x, y)| at(&picture, x as f32, y as f32)[3]);
    assert_eq!(most.fold(0.0, f32::max), 0.0, "there is more than the caret");
    // The strip goes, and a line is there at once. The design comes in over it once its shader is made.
    desk.of = Of::Song(Playhead::Ridge);
    let (picture, moving) = desk.draw(0.016, false, &[]);
    assert!(moving && over(&picture, Playhead::Ridge, 0.2, 0.0)[3] > 0.2 && stands(&picture, 0.2) < 1.0);
    assert!(stands(&desk.settle().1, 0.2) > 20.0);
    // From then on neither of the two is waited for.
    for (of, high) in [(Of::Caret, false), (Of::Song(Playhead::Ridge), true)] {
        desk.of = of;
        let (picture, moving) = desk.draw(0.016, false, &[]);
        assert!(!moving && (stands(&picture, 0.2) > 20.0) == high, "{of:?}");
    }
}

/// The window opens with one shader for its line. The other is made when nobody waits for it.
#[test]
fn what_stands_in_for_a_design_is_made_beside_a_line_that_rests() {
    let Some(mut desk) = Desk::new(Playhead::String, Relief::default()) else { return };
    let made = |desk: &Desk| desk.lines.looks.iter().map(|look| matches!(look, Made::Ready(_))).collect::<Vec<_>>();
    assert_eq!(made(&desk).into_iter().filter(|made| *made).count(), 1);
    assert!(!desk.go(0.016, false, &[]), "the window is drawn on for it");
    // It is waited for once this clock is ahead of the real one, which on a busy computer takes some pictures.
    assert!((0..200).any(|_| {
        desk.go(0.2, false, &[]);
        made(&desk)[PLAIN]
    }));
    assert_eq!(made(&desk).into_iter().filter(|made| *made).count(), 2);
    // On a card that can't draw the design it is all there is.
    let Some(mut desk) = Desk::new(Playhead::Prism, Relief::default()) else { return };
    desk.lines.looks[Of::Song(Playhead::Prism).look()] = Made::Never;
    let (_, picture) = desk.settle();
    let [line, mark] = [0.2, 0.5].map(|share| over(&picture, Playhead::Prism, share, 0.0)[3]);
    assert!(line > 0.2 && mark > 0.9, "a line {line} strong and a caret {mark}");
}

#[test]
fn a_sample_shows_a_design_without_a_song() {
    let Some(mut desk) = Desk::new(Playhead::Dots, Relief::default()) else { return };
    desk.share = None;
    for &design in Playhead::ALL {
        desk.of = Of::Sample(design, 0.4);
        let (_, first) = desk.settle();
        let mark = mark(design);
        let mut here = 0.4 * RECT[2];
        if design == Playhead::Dots {
            // On the dot that is nearest, or there would be a place between two in windows of some widths.
            let [first, apart, ..] = dots(RECT, UNIT).map(|points| points * UNIT);
            here = first + ((here - first) / apart).round() * apart;
        }
        let middle = at(&first, RECT[0] + here, RECT[1] + mark.middle * UNIT);
        assert!(middle[3] > 0.75, "{design:?} has no caret: {middle:?}");
        assert!(shines(&first, 0.05, 0.35) > 1.6 * shines(&first, 0.85, 0.95), "{design:?}");
        // Nothing plays, and nothing moves.
        let (second, moving) = desk.draw(0.5, false, &[]);
        assert!(!moving && apart(&first, &second) == 0.0, "{design:?} moves by itself");
        // A song that plays moves it.
        let playing = desk.play(&kick(0.9), 30);
        assert!(apart(&first, &playing) > 0.1, "{design:?} doesn't show what sounds");
        desk.alive = false;
        desk.settle();
    }
}

/// Of a line 1,180 points long at two pixels to a point, as in a window of the usual size on a Retina display.
#[test]
#[ignore = "a measurement, not a check"]
fn a_line_costs_the_chip() {
    const TIMES: usize = 100;
    let area = |long: f32, unit: f32| (long + 2.0 * REACH) * (TALL + 2.0 * REACH) * unit * unit;
    let known = |design| (design, song(|at| Some(0.3 + 0.7 * at)));
    for (design, relief) in Playhead::ALL.iter().copied().map(known).chain([(Playhead::Ridge, Relief::default())]) {
        let Some(mut desk) = Desk::new(design, relief) else { return };
        desk.play(&kick(0.9), 60);
        let device = desk.card.device.clone();
        let off = Offscreen::new(&device, WINDOW[0], WINDOW[1]);
        let once = |_| {
            let began = std::time::Instant::now();
            desk.card.handing(|encoder| {
                let mut pass = gpu::begin(encoder, &off.view, g::LoadOp::Clear(g::Color::TRANSPARENT));
                (0..TIMES).for_each(|_| desk.lines.draw(&mut pass, OFFSCREEN_FORMAT, [0.0; 2], 0));
            });
            device.poll(g::PollType::wait_indefinitely()).ok();
            began.elapsed().as_secs_f32() * 1e6 / TIMES as f32
        };
        let least = (0..12).map(once).fold(f32::MAX, f32::min);
        println!("{design:?}: {:.0} microseconds a picture", least * area(1180.0, 2.0) / area(RECT[2] / UNIT, UNIT));
    }
}

#[test]
fn what_a_slot_says_of_its_line_is_understood() {
    let all = Playhead::ALL.iter().flat_map(|&design| [Of::Song(design), Of::Sample(design, 0.4)]);
    for of in all.chain([Of::Caret]) {
        assert_eq!(Of::numbered(of.number(), 0.4), of);
        assert!(of.number() < 256 && of.look() < LOOKS);
    }
}

#[test]
fn a_cover_without_colours_gives_silver_and_one_with_them_its_own() {
    for (grey, silver) in [0x000000, 0x202020, 0x808080, 0xf4f4f4].into_iter().zip(SILVER) {
        let [r, g, b, _] = ink(grey, silver);
        assert_eq!([r, g, b], silver);
    }
    // Each keeps which of its channels is the strongest, and is light enough for a dark window.
    for (color, strongest) in COVER.into_iter().zip([2, 2, 0, 0]) {
        let [r, g, b, _] = ink(color, SILVER[0]);
        let channels = [r, g, b];
        assert!(channels[strongest] > 0.99 && channels.iter().all(|channel| (0.13..=1.0).contains(channel)), "{channels:?}");
    }
}

mod dots {
    use super::*;

    #[test]
    fn every_dot_is_on_whole_pixels_and_both_ends_get_the_same() {
        for unit in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            for wide in [303.0, 640.5, 960.0, 1777.0] {
                let rect = [70.0, 60.0, wide, 46.0 * unit];
                let [first, apart, last, half] = dots(rect, unit);
                let [first, apart, half] = [first, apart, half].map(|points| points * unit);
                assert!((apart - apart.round()).abs() < 1e-3 && (2.0 * half - (2.0 * half).round()).abs() < 1e-3, "{apart} and {half} at {unit}");
                let left = rect[0] + first - half;
                assert!((left - left.round()).abs() < 1e-2, "the first begins at {left}");
                let (before, after) = (first - half, wide - (first + last * apart + half));
                assert!(before > -apart && (before - after).abs() <= 1.01 && before.max(after) < apart, "{before} before and {after} after, {wide} at {unit}");
            }
        }
    }

    #[test]
    fn one_dot_looks_like_the_next_and_bars_stand_where_the_song_is() {
        let Some(mut desk) = Desk::new(Playhead::Dots, Relief::default()) else { return };
        let (_, paused) = desk.settle();
        let apart = (7.0 * UNIT).round() as usize;
        let row = |picture: &Picture, up: f32| -> Vec<f32> {
            let y = RECT[1] + (MIDDLE - up) * UNIT;
            (0..RECT[2] as usize).map(|x| at(picture, RECT[0] + x as f32, y)[3]).collect()
        };
        let line = row(&paused, 0.0);
        for part in [100..100 + 20 * apart, 700..700 + 20 * apart] {
            for x in part {
                assert!((line[x] - line[x + apart]).abs() < 0.005, "{} and {} at {x}", line[x], line[x + apart]);
            }
        }
        // Between them there is nothing, and in the middle of each nearly all or a third.
        let most = |from: usize| line[from..from + apart].iter().copied().fold(0.0, f32::max);
        assert!(most(200) > 0.95 && (0.25..0.35).contains(&most(800)) && line[200..200 + apart].contains(&0.0));
        // While it sounds the ones by the caret are bars, the bass next to it, and the ones far away are dots.
        let mut frame = sound(0.0);
        frame.levels[..12].fill(0.9);
        let playing = desk.play(&frame, 40);
        let tall = |share: f32| (0..20).filter(|up| row(&playing, *up as f32)[(share * RECT[2]) as usize - 6..][..12].iter().any(|there| *there > 0.6)).count();
        assert!(tall(0.483) > 8 && tall(0.43) < 6 && tall(0.2) < 3, "{} by the caret, {} further and {} far away", tall(0.483), tall(0.43), tall(0.2));
        assert_eq!(row(&playing, 0.0)[..200], line[..200], "what is far away is as it was");
    }
}

mod string {
    use super::*;

    #[test]
    fn it_swings_between_the_beginning_and_the_caret_and_is_straight_when_nothing_sounds() {
        let Some(mut desk) = Desk::new(Playhead::String, Relief::default()) else { return };
        let (_, paused) = desk.settle();
        // How far over the line there is more than a glow, anywhere between two places.
        let swings = |picture: &Picture, from: f32, to: f32| {
            let shares = || (0..40).map(|step| from + (to - from) * step as f32 / 39.0);
            (1..23).filter(|up| shares().any(|share| light(over(picture, Playhead::String, share, *up as f32)) > 0.30)).count()
        };
        assert!(swings(&paused, 0.05, 0.47) <= 1, "{}", swings(&paused, 0.05, 0.47));
        let playing = desk.play(&sound(0.9), 40);
        assert!((5..15).contains(&swings(&playing, 0.30, 0.47)), "{} points", swings(&playing, 0.30, 0.47));
        assert_eq!(swings(&playing, 0.55, 0.95), 0, "past the caret it is still");
        // It is held at its beginning.
        assert!(swings(&playing, 0.0, 0.004) <= 2, "{}", swings(&playing, 0.0, 0.004));
    }
}

mod prism {
    use super::*;

    #[test]
    fn what_sounds_comes_out_as_its_colour() {
        let Some(mut desk) = Desk::new(Playhead::Prism, Relief::default()) else { return };
        // How much red and how much blue there is past the prism, under the line and over it.
        let tints = |picture: &Picture| {
            let part = |rows: std::ops::Range<i32>| {
                let sum = rows.flat_map(|up| (55..75).map(move |share| (share as f32 / 100.0, up as f32 / 2.0)))
                    .map(|(share, up)| over(picture, Playhead::Prism, share, up)).fold([0.0; 2], |[red, blue], [r, _, b, _]| [red + r, blue + b]);
                sum.map(|sum| sum / 100.0)
            };
            [part(-28..-4), part(4..28)]
        };
        let only = |bands: std::ops::Range<usize>| {
            let mut frame = sound(0.0);
            frame.levels[bands].fill(0.95);
            (frame.layers.bass, frame.layers.mid) = (0.5, 0.5);
            frame
        };
        let [bass, treble] = [0..12, 36..48].map(|bands| tints(&desk.play(&only(bands), 60)));
        assert!(bass[0][0] > 4.0 * bass[1][1] && bass[0][0] > 2.0 * bass[0][1], "the bass is red, and lowest: {bass:?}");
        assert!(treble[1][1] > 4.0 * treble[0][0] && treble[1][1] > 1.5 * treble[1][0], "the treble is violet, and highest: {treble:?}");
    }
}

mod mercury {
    use super::*;

    /// How thick the metal is at a share of the way along, in points.
    fn thick(picture: &Picture, share: f32) -> f32 {
        let x = RECT[0] + share * RECT[2];
        (0..RECT[3] as u32).map(|row| at(picture, x, RECT[1] + row as f32)).filter(|pixel| pixel[3] > 0.9).count() as f32 / UNIT
    }

    #[test]
    fn a_thread_runs_into_a_drop_and_a_beat_sends_ripples_down_it() {
        let Some(mut desk) = Desk::new(Playhead::Mercury, Relief::default()) else { return };
        let (_, paused) = desk.settle();
        assert!((3.3..5.0).contains(&thick(&paused, 0.2)) && (12.5..15.0).contains(&thick(&paused, 0.4999)), "{} and {}", thick(&paused, 0.2), thick(&paused, 0.4999));
        assert_eq!(thick(&paused, 0.7), 0.0, "after the drop there is the groove alone");
        let playing = desk.play(&kick(1.0), 20);
        // By how much its thickness differs within sixty points before the drop, down to a part of a pixel.
        let along = |picture: &Picture| {
            let metal = |share: f32| (0..RECT[3] as u32).map(|row| ((at(picture, RECT[0] + share * RECT[2], RECT[1] + row as f32)[3] - 0.6) / 0.4).max(0.0)).sum::<f32>() / UNIT;
            let all: Vec<f32> = (0..90).map(|step| metal(0.38 + 0.001 * step as f32)).collect();
            all.iter().copied().fold(0.0, f32::max) - all.iter().copied().fold(f32::MAX, f32::min)
        };
        assert!(along(&paused) < 0.1 && along(&playing) > 0.4, "{} and {}", along(&paused), along(&playing));
    }
}

mod ridge {
    use super::*;

    #[test]
    fn it_stands_as_tall_as_the_song_is_loud_and_is_low_where_nobody_heard_it() {
        // A quiet half, a loud part, one that was skipped, and a loud end.
        let relief = song(|at| if at < 0.4 { Some(0.4) } else if (0.6..0.8).contains(&at) { None } else { Some(1.0) });
        let Some(mut desk) = Desk::new(Playhead::Ridge, relief) else { return };
        let (picture, moving) = desk.draw(0.016, false, &[]);
        assert!(!moving, "nothing plays, and what a page opens with is there");
        let (quiet, loud, skipped, end) = (stands(&picture, 0.2), stands(&picture, 0.45), stands(&picture, 0.7), stands(&picture, 0.9));
        assert!((9.0..13.0).contains(&quiet) && (25.0..30.0).contains(&loud), "{quiet} and {loud}");
        assert!(HILLS.contains(&skipped) && (25.0..30.0).contains(&end), "{skipped} and {end}");
        // Its foot goes all the way, and ends where the song does.
        let foot = |share: f32| at(&picture, RECT[0] + share * RECT[2], (RECT[1] + FOOT * UNIT).round())[3];
        assert!([0.01, 0.2, 0.7, 0.99].iter().all(|share| foot(*share) > 0.2), "{:?}", [0.01, 0.7, 0.99].map(foot));
    }

    #[test]
    fn it_is_in_the_covers_colours_up_to_the_caret_and_pale_after_it() {
        let Some(mut desk) = Desk::new(Playhead::Ridge, song(|_| Some(1.0))) else { return };
        let (picture, _) = desk.draw(0.016, false, &[]);
        let inside = |share: f32| over(&picture, Playhead::Ridge, share, 10.0);
        for share in [0.1, 0.25, 0.4] {
            assert!(colour(inside(share)) > 0.2 && inside(share)[3] > 0.6, "{:?} at {share}", inside(share));
        }
        for share in [0.6, 0.75, 0.9] {
            assert!(colour(inside(share)) < 0.08 && (0.08..0.4).contains(&inside(share)[3]), "{:?} at {share}", inside(share));
        }
        // One gives way to the other under the caret.
        let row = |x: f32| at(&picture, x, RECT[1] + (FOOT - 20.0) * UNIT);
        let middle = RECT[0] + 0.5 * RECT[2];
        assert!(row(middle - 4.0)[3] > row(middle + 3.0)[3] + 0.15, "{:?} before it and {:?} after", row(middle - 4.0), row(middle + 3.0));
    }

    #[test]
    fn the_step_that_sounds_is_there_up_to_the_caret_before_it_is_over() {
        let step = 1.0 / STEPS as f32;
        // Known up to a step and a half before the caret, and nothing after it.
        let Some(mut desk) = Desk::new(Playhead::Ridge, song(|at| (at < 0.5 - 1.5 * step).then_some(1.0))) else { return };
        let (picture, _) = desk.draw(0.016, false, &[]);
        assert!(reaches(&picture, 0.5 - 0.6 * step, 0.7) > 24.0, "a gap before the caret");
        assert!(HILLS.contains(&stands(&picture, 0.5 + 14.0 * step)), "it goes on past the caret");
        // The song goes on, and nobody hears it: what is known ends where it does.
        desk.share = Some(0.6);
        let (picture, _) = desk.draw(0.016, false, &[]);
        assert!(stands(&picture, 0.49) > 24.0 && [0.52, 0.58].iter().all(|share| HILLS.contains(&stands(&picture, *share))));
    }

    #[test]
    fn one_song_grows_out_of_the_other_and_comes_to_rest() {
        let Some(mut desk) = Desk::new(Playhead::Ridge, song(|_| Some(1.0))) else { return };
        assert!(!desk.draw(0.016, false, &[]).1);
        desk.relief.open(Some("a".into()), song(|at| (at < 0.5).then_some(if at < 0.25 { 1.0 } else { 0.4 })));
        let (picture, moving) = desk.draw(0.1, false, &[]);
        assert!(moving && (15.0..26.0).contains(&stands(&picture, 0.4)), "{} high after a tenth of a second", stands(&picture, 0.4));
        let (pictures, picture) = desk.settle();
        assert!((20..80).contains(&pictures), "it took {pictures} pictures");
        assert!((9.0..13.0).contains(&stands(&picture, 0.4)) && HILLS.contains(&stands(&picture, 0.75)));
        // With motion off it is there at once.
        desk.relief.open(Some("a".into()), song(|_| Some(1.0)));
        let (picture, moving) = desk.draw(0.016, true, &[]);
        assert!(!moving && stands(&picture, 0.75) > 25.0);
    }

    /// The part of a picture between two shares of the way along the line, from two points over it upwards.
    fn part(picture: &Picture, from: f32, to: f32) -> Picture {
        let columns = (RECT[0] + from * RECT[2]) as u32..(RECT[0] + to * RECT[2]) as u32;
        let rows = RECT[1] as u32..(RECT[1] + (FOOT - 2.0) * UNIT) as u32;
        rows.flat_map(|y| columns.clone().map(move |x| (x, y))).map(|(x, y)| at(picture, x as f32, y as f32)).collect()
    }

    #[test]
    fn a_song_nobody_has_heard_is_low_hills_from_its_first_second() {
        let Some(mut desk) = Desk::new(Playhead::Ridge, Relief::default()) else { return };
        desk.share = Some(0.0);
        let (picture, moving) = desk.draw(0.016, false, &[]);
        assert!(!moving, "it moves while nothing plays");
        let tall: Vec<f32> = (8..95).map(|share| stands(&picture, share as f32 / 100.0)).collect();
        let (low, high) = (tall.iter().copied().fold(f32::MAX, f32::min), tall.iter().copied().fold(0.0, f32::max));
        assert!(HILLS.contains(&low) && HILLS.contains(&high) && high > low + 5.0, "hills between {low} and {high}");
        for share in [0.2, 0.5, 0.9] {
            let inside = over(&picture, Playhead::Ridge, share, 2.0);
            assert!(colour(inside) < 0.06 && (0.1..0.35).contains(&inside[3]), "{inside:?} at {share}");
        }
        // They come out of the line where the song begins, and go back into it where it ends.
        desk.share = Some(0.5);
        let (picture, _) = desk.draw(0.016, false, &[]);
        assert!([0.004, 0.996].iter().all(|share| reaches(&picture, *share, 0.01) == 0.0) && stands(&picture, 0.05) > 3.0);
    }

    #[test]
    fn the_hills_say_nothing_of_the_song_and_give_way_to_it() {
        // One that was quiet as far as it was heard, and one that was loud. Neither was heard between a fifth and a third.
        let heard = |loud: f32| song(move |at| (at < 0.2 || (0.33..0.5).contains(&at)).then_some(loud));
        let [quiet, loud] = [0.3, 1.0].map(|loud| Desk::new(Playhead::Ridge, heard(loud)).map(|mut desk| desk.draw(0.016, false, &[]).0));
        let (Some(quiet), Some(loud)) = (quiet, loud) else { return };
        for (from, to) in [(0.22, 0.31), (0.53, 1.0)] {
            assert_eq!(apart(&part(&quiet, from, to), &part(&loud, from, to)), 0.0, "between {from} and {to}");
        }
        // Behind the caret they are in the cover's colours too, and what was heard stands over them.
        let skipped = over(&loud, Playhead::Ridge, 0.27, 2.0);
        assert!(colour(skipped) > 0.15 && HILLS.contains(&stands(&loud, 0.27)) && stands(&loud, 0.4) > 24.0, "{skipped:?}");
        // A song that is known all through has none, not even at its two ends, where it comes out of nothing itself. This
        // one is silent but for its middle.
        let relief = song(|at| Some(if (0.45..0.55).contains(&at) { 1.0 } else { 1e-3 }));
        let Some(mut desk) = Desk::new(Playhead::Ridge, relief) else { return };
        let (silent, _) = desk.draw(0.016, false, &[]);
        let most = [(0.0, 0.42), (0.58, 1.0)].map(|(from, to)| part(&silent, from, to).iter().map(|pixel| pixel[3]).fold(0.0, f32::max));
        assert_eq!(most, [0.0; 2], "there are hills in a song that is known");
    }

    #[test]
    fn the_hills_drift_while_the_song_plays_and_rise_with_it_where_it_is() {
        let Some(mut desk) = Desk::new(Playhead::Ridge, Relief::default()) else { return };
        let first = desk.play(&sound(0.0), 60);
        let later = desk.play(&sound(0.0), 180);
        let drift = apart(&part(&first, 0.6, 0.95), &part(&later, 0.6, 0.95));
        assert!((0.03..0.2).contains(&drift), "{drift} in three seconds");
        let (loud, _) = desk.draw(0.001, false, &[kick(1.0)]);
        let lifted = |share: f32, least: f32| reaches(&loud, share, least) - reaches(&later, share, least);
        let (here, far) = (lifted(0.49, 0.3), [lifted(0.3, 0.3), lifted(0.7, 0.1)]);
        assert!(here > 2.0 && far == [0.0; 2], "{here} by the caret and {far:?} far from it");
    }

    #[test]
    fn a_kick_lifts_it_where_the_song_is_and_nowhere_else() {
        let Some(mut desk) = Desk::new(Playhead::Ridge, song(|_| Some(0.8))) else { return };
        let before = desk.play(&sound(0.5), 30);
        let (after, _) = desk.draw(0.001, false, &[kick(0.5)]);
        let lifted = |share: f32| reaches(&after, share, 0.5) - reaches(&before, share, 0.5);
        assert!(lifted(0.492) > 4.0 && lifted(0.4) == 0.0 && lifted(0.6) == 0.0, "{} and {}", lifted(0.492), lifted(0.4));
    }
}

mod sand {
    use super::*;

    /// How high it lies at a share of the way along, in points: up to where hardly a pixel is covered any more.
    fn lies(picture: &Picture, share: f32) -> f32 {
        let covered = |up: f32| (0..24).filter(|x| over(picture, Playhead::Sand, share + (*x as f32 - 12.0) / RECT[2], up)[3] > 0.35).count();
        (1..60).map(|half| half as f32 / 2.0).take_while(|up| covered(*up) > 8).last().unwrap_or(0.0)
    }

    #[test]
    fn it_lies_as_high_as_the_song_was_loud_and_only_where_the_song_has_been() {
        let relief = song(|at| if at < 0.2 { Some(0.8) } else if (0.3..0.4).contains(&at) { None } else { Some(1.0) });
        let Some(mut desk) = Desk::new(Playhead::Sand, relief) else { return };
        let (_, picture) = desk.settle();
        let [quiet, loud, skipped, late] = [0.1, 0.25, 0.35, 0.45].map(|share| lies(&picture, share));
        assert!((9.0..16.0).contains(&quiet) && (22.0..28.0).contains(&loud) && (22.0..28.0).contains(&late), "{quiet}, {loud} and {late}");
        assert!(skipped < 3.0 && lies(&picture, 0.52) < 1.0 && lies(&picture, 0.8) < 1.0, "{skipped} and {}", lies(&picture, 0.8));
        // It is taken away again by who goes back.
        desk.share = Some(0.22);
        desk.settle();
        assert!(lies(&desk.settle().1, 0.45) < 1.0);
    }
}
