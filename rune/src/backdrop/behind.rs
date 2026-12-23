//! What the pointer does to the ribbed glass behind a page's heading (`band`), in the version the listener chose
//! (`settings::Behind`).
//!
//! Each version is a play of its own, which the processor works out while something of it moves, and a small shader
//! that shows it on the glass. All of them see the glass and the pointer the same way, and at rest there is little
//! or nothing of them: the light is what the page is headed with.
//!
//! One shader for all of them, with a switch in it, would have to be made before the window opens, and every pixel
//! would carry the others along. So each is made when it is first chosen.

use crate::settings::Behind;
use rune_gpu as g;
use std::ops::Range;

mod blocks;
mod koi;
mod prism;
mod record;
mod spring;
mod strings;
mod wave;

/// The glass of a band as its play sees it, in points of the smallest interface: a play is worked out in those, and
/// goes as far on every display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glass {
    /// How wide and how high it is.
    pub size: [f32; 2],
    /// How wide each of its ribs is.
    pub rib: f32,
}

impl Glass {
    /// How many ribs there are on either side of its middle, where two of them meet.
    pub fn half(self) -> usize {
        // A little less, or a glass that is just so many ribs wide would have one more of them now and then.
        (self.size[0] * 0.5 / self.rib.max(0.5) - 1e-3).ceil().clamp(1.0, Self::MOST as f32 / 2.0) as usize
    }

    /// How many there are, the last of them cut by the glass's edge.
    pub fn ribs(self) -> usize {
        2 * self.half()
    }

    /// More than a page 5,000 points wide has with the narrowest there are.
    const MOST: usize = 1200;
}

/// The pointer's lamp behind that glass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Hand {
    /// Where it is, from the glass's upper left corner.
    pub at: [f32; 2],
    /// How brightly it is lit, 0 to 1.
    pub lit: f32,
    /// How fast it goes, in points a second.
    pub pace: [f32; 2],
    /// The middle of the page's cover and how far that is from its edges, where there is one.
    pub cover: Option<[f32; 3]>,
}

impl Hand {
    pub fn speed(&self) -> f32 {
        self.pace[0].hypot(self.pace[1])
    }
}

/// What a version's shader is told of its play.
#[derive(Default)]
pub(super) struct Told {
    /// The rows of its texture that are told, and what is in them, row after row. None where nothing is to be seen:
    /// the shader then takes the glass to be at rest. The texture holds on to the other rows.
    pub rows: Range<usize>,
    pub cells: Vec<u8>,
    pub own: [f32; 4],
}

/// One version on one glass.
pub(super) trait Play: Send {
    /// It is on this glass from now on, and set like this (`Heading::knobs`). Another glass is at rest.
    fn fit(&mut self, glass: Glass, knobs: [f32; 3]);

    /// The pointer came from there to where it is now.
    fn stir(&mut self, _from: [f32; 2], _hand: &Hand) {}

    /// The page's cover has come down on the glass: its middle, and how far that is from its edges.
    fn land(&mut self, _at: [f32; 2], _half: f32) {}

    /// Goes on by `dt` seconds. True while something of it still moves.
    fn step(&mut self, dt: f32, hand: &Hand) -> bool;

    fn calm(&mut self);

    /// The size of the texture its shader reads: cells to a row, and rows.
    fn field(&self) -> [u32; 2];

    /// `told` has no rows and no cells in it yet.
    fn tell(&mut self, told: &mut Told);
}

/// How a version is drawn.
pub(super) struct Look {
    pub label: &'static str,
    pub source: String,
    /// Of the texture its shader reads.
    pub field: g::TextureFormat,
}

pub(super) fn look(behind: Behind) -> Look {
    const NOISE: &str = include_str!("behind/noise.wgsl");
    const STRIP: &str = include_str!("behind/strip.wgsl");
    const WORDS: &str = include_str!("behind/words.wgsl");
    let (label, field, own): (_, _, &[&str]) = match behind {
        Behind::Strings => ("strings", g::TextureFormat::Rgba16Float, &[STRIP, WORDS, include_str!("behind/strings.wgsl")]),
        Behind::Prism => ("prism", g::TextureFormat::Rgba16Float, &[NOISE, WORDS, include_str!("behind/prism.wgsl")]),
        Behind::Blocks => ("blocks", g::TextureFormat::Rgba16Float, &[WORDS, include_str!("behind/blocks.wgsl")]),
        Behind::Koi => ("koi", g::TextureFormat::Rgba16Float, &[NOISE, WORDS, include_str!("behind/koi.wgsl")]),
        Behind::Record => ("record", g::TextureFormat::Rgba16Float, &[WORDS, include_str!("behind/record.wgsl")]),
        Behind::Wave => ("wave", g::TextureFormat::Rgba8Unorm, &[include_str!("behind/wave.wgsl")]),
    };
    let clear = if behind.uncovers() { include_str!("behind/clear.wgsl") } else { "" };
    Look { label, source: [&[include_str!("behind/glass.wgsl"), clear], own].concat().concat(), field }
}

pub(super) fn play(behind: Behind) -> Box<dyn Play> {
    match behind {
        Behind::Strings => Box::new(strings::Strings::default()),
        Behind::Prism => Box::new(prism::Prism::default()),
        Behind::Blocks => Box::new(blocks::Blocks::default()),
        Behind::Koi => Box::new(koi::Koi::default()),
        Behind::Record => Box::new(record::Record::default()),
        Behind::Wave => Box::new(wave::Wave::default()),
    }
}

/// From 0 at `from` to 1 at `to`, and slow at both ends.
fn eased(from: f32, to: f32, at: f32) -> f32 {
    let part = ((at - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// These as a texture of 16-bit floats has them, at the end of `cells`. What is too small for one is nothing.
fn halves(values: &[f32], cells: &mut Vec<u8>) {
    cells.reserve(values.len() * 2);
    cells.extend(values.iter().flat_map(|value| half(*value).to_le_bytes()));
}

fn half(value: f32) -> u16 {
    let bits = value.to_bits();
    let (sign, rest) = ((bits >> 16) as u16 & 0x8000, (bits & 0x7fff_ffff).min(0x477f_e000));
    let short = if rest < 0x3880_0000 { 0 } else { (rest - 0x3800_0000) >> 13 };
    sign | short as u16
}

/// Numbers from 0 to 1 by chance, the same on every computer.
#[derive(Clone)]
struct Dice(u32);

impl Default for Dice {
    fn default() -> Dice {
        Dice(0x9e37_79b9)
    }
}

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}

/// The four cells round each place on a rib of so many, as a shader wants them that goes from one cell into the next
/// in a curve: one place more than there are cells. The glass is a mirror at its upper and lower edge.
fn fours<T: Copy>(rib: &[T]) -> impl Iterator<Item = [T; 4]> + '_ {
    let last = rib.len() - 1;
    (0..=rib.len()).map(move |place| [0, 1, 2, 3].map(|on| rib[(place + on).saturating_sub(2).min(last)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;
    const GLASS: Glass = Glass { size: [560.0, 210.0], rib: 7.0 };
    /// Each version on a glass, set to `knob` of the way from the least to the most there is of each.
    fn all(knob: f32) -> impl Iterator<Item = (Behind, Box<dyn Play>)> {
        Behind::ALL.iter().map(move |behind| {
            let mut play = play(*behind);
            play.fit(GLASS, behind.knobs().map(|(_, range)| range.start() + (range.end() - range.start()) * knob));
            (*behind, play)
        })
    }

    fn told(play: &mut dyn Play) -> Told {
        let mut told = Told::default();
        play.tell(&mut told);
        told
    }

    /// A hand goes over the glass and back for a second.
    fn sweep(play: &mut dyn Play) -> Hand {
        let at = |frame: i32| [280.0 + 200.0 * (frame as f32 * 0.15).sin(), 105.0 + 60.0 * (frame as f32 * 0.11).cos()];
        let (mut hand, mut moves) = (Hand::default(), 0);
        for frame in 1..=60 {
            let ([x, y], [left, top]) = (at(frame), at(frame - 1));
            hand = Hand { at: [x, y], lit: 1.0, pace: [(x - left) / FRAME, (y - top) / FRAME], cover: Some([130.0, 130.0, 100.0]) };
            play.stir([left, top], &hand);
            moves += usize::from(play.step(FRAME, &hand));
        }
        assert!(moves > 50, "it moves in {moves} of 60 pictures while a hand goes over it");
        hand
    }

    /// How many seconds it takes until nothing of it moves, and thirty if it never comes to that.
    fn stills(play: &mut dyn Play, hand: &Hand) -> f32 {
        (1..1800).find(|_| !play.step(FRAME, hand)).unwrap_or(1800) as f32 * FRAME
    }

    /// Nothing but a frame draws a version, and a frame that nothing moves in is one for nothing.
    #[test]
    fn each_version_comes_to_rest_under_a_hand_that_rests_and_after_one_that_goes() {
        for (behind, mut play) in all(0.5) {
            let hand = Hand { pace: [0.0; 2], ..sweep(&mut *play) };
            let rests = stills(&mut *play, &hand);
            let gone = stills(&mut *play, &Hand { lit: 0.0, ..hand });
            println!("{behind:?} rests {rests:.1} s after the hand does, and {gone:.1} s after it has gone");
            assert!(rests < 12.0 && gone < 12.0, "{behind:?} never rests: {rests} s, {gone} s");
            // What it told last, and then whether there is anything left.
            told(&mut *play);
            assert!(told(&mut *play).rows.is_empty(), "{behind:?} has something left to show");
        }
    }

    #[test]
    fn what_a_version_tells_fits_its_texture() {
        for (behind, mut play) in all(0.5).chain(all(0.0)).chain(all(1.0)) {
            sweep(&mut *play);
            let [across, down] = play.field();
            let Told { rows, cells, own } = told(&mut *play);
            let bytes = match look(behind).field {
                g::TextureFormat::R16Float => 2,
                g::TextureFormat::Rg16Float | g::TextureFormat::Rgba8Unorm => 4,
                g::TextureFormat::Rgba16Float => 8,
                other => panic!("{other:?}"),
            };
            assert_eq!(cells.len(), across as usize * rows.len() * bytes, "{behind:?}");
            assert!(rows.end <= down as usize && (1..=4096).contains(&across) && own.iter().all(|own| own.is_finite()), "{behind:?}");
        }
    }

    #[test]
    fn no_version_minds_a_hand_that_is_nowhere_or_a_glass_that_is_none() {
        for (behind, mut play) in all(1.0) {
            for nowhere in [f32::NAN, f32::INFINITY, -1e9, 1e30] {
                let hand = Hand { at: [nowhere, 40.0], lit: 1.0, pace: [nowhere; 2], cover: Some([nowhere; 3]) };
                play.stir([100.0, 40.0], &hand);
                play.land([nowhere, nowhere], 90.0);
                play.step(FRAME, &hand);
                play.stir([nowhere; 2], &Hand { at: [100.0, 40.0], lit: 1.0, ..Hand::default() });
                play.step(FRAME, &Hand::default());
            }
            sweep(&mut *play);
            let told = told(&mut *play);
            assert!(told.own.iter().all(|own| own.is_finite()), "{behind:?}");
            if look(behind).field != g::TextureFormat::Rgba8Unorm {
                // All of a half's power set is no number.
                assert!(told.cells.as_chunks::<2>().0.iter().all(|half| u16::from_le_bytes(*half) & 0x7c00 != 0x7c00), "{behind:?}");
            }
            for size in [[0.0; 2], [3.0, 1.0], [9000.0, 280.0]] {
                play.fit(Glass { size, rib: 4.0 }, [1.0; 3]);
                play.step(FRAME, &Hand { at: [1.0; 2], lit: 1.0, ..Hand::default() });
                self::told(&mut *play);
            }
        }
    }

    #[test]
    fn a_glass_is_whole_ribs_from_its_middle_out() {
        let glass = |wide: f32, rib: f32| Glass { size: [wide, 300.0], rib };
        assert_eq!((glass(840.0, 7.0).ribs(), glass(841.0, 7.0).ribs()), (120, 122));
        assert_eq!(glass(360.0, 9.0).half(), 20);
        assert!(glass(1e9, 7.0).ribs() <= Glass::MOST && glass(0.0, 0.0).ribs() == 2);
    }

    #[test]
    fn a_number_is_as_a_texture_has_it() {
        let whole = |half: u16| {
            let (sign, power, rest) = (1.0 - 2.0 * f32::from(half >> 15), i32::from(half >> 10 & 31), f32::from(half & 1023));
            if power == 0 { sign * rest / 1024.0 * 2f32.powi(-14) } else { sign * (1.0 + rest / 1024.0) * 2f32.powi(power - 15) }
        };
        for value in [0.0, 1.0, -1.0, 0.3, -17.31, 1.5, 0.0007, 255.0, 65_504.0] {
            assert!((whole(half(value)) - value).abs() <= value.abs() / 1000.0, "{value} is {}", whole(half(value)));
        }
        assert_eq!([1e9, -1e9, f32::INFINITY, 1e-9].map(|value| whole(half(value))), [65_504.0, -65_504.0, 65_504.0, 0.0]);
        let mut cells = Vec::new();
        halves(&[1.0, -2.0], &mut cells);
        assert_eq!(cells, [0x00, 0x3c, 0x00, 0xc0]);
    }

    #[test]
    fn chance_is_even() {
        let mut dice = Dice::default();
        let rolls: Vec<f32> = (0..10_000).map(|_| dice.roll()).collect();
        assert!(rolls.iter().all(|roll| (0.0..1.0).contains(roll)));
        for tenth in 0..10 {
            let there = rolls.iter().filter(|roll| (**roll * 10.0) as usize == tenth).count();
            assert!((900..1100).contains(&there), "{there} of ten thousand in the {tenth}th tenth");
        }
    }

    #[test]
    fn a_place_on_a_rib_has_the_four_cells_round_it() {
        let rib: Vec<u8> = (0..44).collect();
        let fours: Vec<_> = fours(&rib).collect();
        assert_eq!(fours.len(), 45);
        assert_eq!([fours[0], fours[1], fours[2], fours[7]], [[0, 0, 0, 1], [0, 0, 1, 2], [0, 1, 2, 3], [5, 6, 7, 8]]);
        assert_eq!([fours[43], fours[44]], [[41, 42, 43, 43], [42, 43, 43, 43]]);
    }
}
