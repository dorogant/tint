//! The soft copy of the playing cover that lies behind the pages it is played on, where the
//! window's background is the quiet gradient: large, dim, and blurred until only its light
//! is left.
//!
//! It is made once a song, small, and stretched over the page. Rune blurred, dimmed and
//! stretched it again for every picture of the window, which was more than half of what
//! those pages cost the graphics chip.

use super::gpu::{self, Blit};
use crate::fx;
use crate::model::ArtId;
use rune::Pixels;
use rune_gpu as g;

/// The copy's side in pixels. Blurred this far, nothing shows between two of them.
const SIDE: usize = 96;

/// The blur's sigma in those pixels, a fortieth of the side, and how many it looks at to either side.
const SIGMA: f32 = SIDE as f32 / 40.0;
const TAPS: isize = 7;

/// How strongly the cover shows behind its pages, and how bright they may get with it: small
/// words at three fifths of white still keep 3.7 to 1 on them, the rest 6.7.
const STRENGTH: f32 = 0.42;
const BRIGHTEST: f32 = 0.36;

/// Seconds one song's cover takes to give way to the next one's.
const TURN: f32 = 0.4;

/// What there is of a cover to be copied: its pixels, and how bright it gets (`Artwork::light`).
pub(crate) type Cover<'a> = (&'a Pixels, f32);

/// A colour of the cover as it lies on the page, premultiplied: `STRENGTH` of it, and over that
/// and the window's gradient as much shade as the two need where the cover is pale.
fn laid(light: f32, color: [f32; 3]) -> [f32; 4] {
    let shade = 1.0 - BRIGHTEST / (light * STRENGTH + fx::BRIGHTEST * (1.0 - STRENGTH)).max(BRIGHTEST);
    let dark = fx::channels(fx::SHADE);
    let [r, g, b] = [0, 1, 2].map(|channel| color[channel] * STRENGTH * (1.0 - shade) + dark[channel] * shade);
    [r, g, b, (1.0 - (1.0 - STRENGTH) * (1.0 - shade)) * 255.0]
}

/// The cover `side` pixels across and down and blurred, its channels from 0 to 255: a blur of
/// `sigma` of those pixels, which looks at `taps` of them to either side.
pub(super) fn soft(cover: &Pixels, side: usize, sigma: f32, taps: isize) -> Option<Vec<[f32; 3]>> {
    let mut small = cover.with_rgba(|width, height, rgba| {
        let (width, height) = (width as usize, height as usize);
        let mut small = vec![[0.0f32; 3]; side * side];
        for (at, mean) in small.iter_mut().enumerate() {
            // Every pixel of the cover's that falls in this one, or the one there where it is smaller.
            let part = |at: usize, long: usize| (at * long / side, ((at + 1) * long / side).max(at * long / side + 1).min(long));
            let ((left, right), (top, bottom)) = (part(at % side, width), part(at / side, height));
            let mut read = 0.0;
            for (x, y) in (top..bottom).flat_map(|y| (left..right).map(move |x| (x, y))) {
                let Some(pixel) = rgba.get((y * width + x) * 4..).and_then(|rest| rest.first_chunk::<3>()) else { continue };
                read += 1.0;
                mean.iter_mut().zip(pixel).for_each(|(sum, channel)| *sum += f32::from(*channel));
            }
            mean.iter_mut().for_each(|sum| *sum /= f32::max(read, 1.0));
        }
        small
    })?;
    let weights: Vec<f32> = (-taps..=taps).map(|away| (-((away * away) as f32) / (2.0 * sigma * sigma)).exp()).collect();
    let total: f32 = weights.iter().sum();
    // Down, then across: each writes its rows as columns, so the two leave it as it was.
    for _ in 0..2 {
        let mut turned = vec![[0.0f32; 3]; side * side];
        for (at, sum) in turned.iter_mut().enumerate() {
            let (column, row) = (at / side, at % side);
            for (weight, away) in weights.iter().zip(-taps..) {
                let from = row.saturating_add_signed(away).min(side - 1) * side + column;
                sum.iter_mut().zip(small[from]).for_each(|(sum, channel)| *sum += channel * weight / total);
            }
        }
        small = turned;
    }
    Some(small)
}

/// The copy's pixels, row by row.
fn copy((pixels, light): Cover) -> Option<Vec<u8>> {
    let small = soft(pixels, SIDE, SIGMA, TAPS)?;
    Some(small.into_iter().flat_map(|color| laid(light, color).map(|channel| channel.round() as u8)).collect())
}

/// The playing cover's copy, and how far it has come out of the last song's.
#[derive(Default)]
struct Copies {
    of: Option<ArtId>,
    now: Vec<u8>,
    last: Vec<u8>,
    /// Seconds until only `now` is left.
    left: f32,
    /// A page showed it in the last frame.
    seen: bool,
}

impl Copies {
    /// `step` seconds on, with the cover that plays: nothing is there for a song without one. True when the
    /// copy has other pixels than before.
    fn follow(&mut self, playing: Option<(&ArtId, Cover)>, step: f32, still: bool) -> bool {
        let mut changed = self.left > 0.0;
        self.left = if still { 0.0 } else { (self.left - step).max(0.0) };
        let id = playing.map(|(id, _)| id);
        if (self.now.is_empty() || self.of.as_ref() != id)
            && let Some(copy) = playing.map_or_else(|| Some(vec![0; SIDE * SIDE * 4]), |(_, cover)| copy(cover))
        {
            // A page that is only being opened has shown no other song.
            let turns = self.seen && !still;
            (self.last, self.left) = if turns { (self.pixels(), TURN) } else { (Vec::new(), 0.0) };
            (self.of, self.now, changed) = (id.cloned(), copy, true);
        }
        self.seen = true;
        changed
    }

    fn pixels(&self) -> Vec<u8> {
        let left = (self.left / TURN).clamp(0.0, 1.0);
        let left = left * left * (3.0 - 2.0 * left);
        if left <= 0.0 || self.last.len() != self.now.len() {
            return self.now.clone();
        }
        self.now.iter().zip(&self.last).map(|(now, last)| (f32::from(*now) + (f32::from(*last) - f32::from(*now)) * left).round() as u8).collect()
    }
}

/// The copy as the window lays it over its pages.
pub(crate) struct Depth {
    copies: Copies,
    texture: g::Texture,
    pub given: g::BindGroup,
}

impl Depth {
    pub const SIZE: [u32; 2] = [SIDE as u32; 2];

    /// `quads` are what will draw it.
    pub fn new(device: &g::Device, quads: &Blit) -> Depth {
        let texture = gpu::written(device, "depth", Depth::SIZE);
        let given = quads.picture(device, &texture.create_view(&Default::default()));
        Depth { copies: Copies::default(), texture, given }
    }

    /// `step` seconds on, while a page shows it: the copy is made anew when another song plays,
    /// and comes out of the one before. True while it still does.
    pub fn follow(&mut self, queue: &g::Queue, playing: Option<(&ArtId, Cover)>, step: f32, still: bool) -> bool {
        if self.copies.follow(playing, step, still) {
            gpu::write(queue, &self.texture, Depth::SIZE, &self.copies.pixels());
        }
        self.copies.left > 0.0
    }

    /// No page shows it.
    pub fn rest(&mut self) {
        (self.copies.seen, self.copies.left) = (false, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cover `side` pixels across, each pixel as `paint` says for its column and row.
    fn cover(side: u32, paint: impl Fn(u32, u32) -> [u8; 3]) -> Pixels {
        let rgba = (0..side * side).flat_map(|at| { let [r, g, b] = paint(at % side, at / side); [r, g, b, 255] }).collect();
        Pixels::from_rgba(side, side, rgba)
    }

    fn at(copy: &[u8], x: usize, y: usize) -> [u8; 4] {
        copy[(y * SIDE + x) * 4..][..4].try_into().expect("four channels")
    }

    #[test]
    fn a_cover_of_one_colour_lies_there_in_it_whatever_size_it_was_decoded_at() {
        let color = [40, 90, 160];
        for side in [30, 96, 300] {
            let copy = copy((&cover(side, |_, _| color), 0.3)).expect("pixels that can be read");
            let wanted = laid(0.3, color.map(f32::from)).map(|channel| channel.round() as u8);
            assert_eq!(copy.len(), SIDE * SIDE * 4);
            assert!(copy.chunks(4).all(|pixel| pixel.iter().zip(wanted).all(|(is, wanted)| is.abs_diff(wanted) <= 1)), "{side}");
            // A dark cover needs no shade: this much of it, and the rest is the page's.
            assert_eq!(wanted[3], (STRENGTH * 255.0).round() as u8);
        }
    }

    #[test]
    fn its_edges_are_soft_and_its_sides_keep_their_places() {
        let copy = copy((&cover(200, |x, y| if x < 100 { [0; 3] } else if y < 100 { [200; 3] } else { [100; 3] }), 0.2)).expect("readable");
        let [top, bottom] = [10, SIDE - 10].map(|y| (0..SIDE).map(|x| at(&copy, x, y)[0]).collect::<Vec<_>>());
        assert!(top.windows(2).all(|pair| pair[1] >= pair[0] && pair[1] - pair[0] <= 16), "{top:?}");
        assert_eq!((top[0], bottom[0]), (0, 0));
        assert_eq!(top[SIDE - 1], (200.0 * STRENGTH).round() as u8);
        assert_eq!(bottom[SIDE - 1], (100.0 * STRENGTH).round() as u8);
    }

    #[test]
    fn no_cover_makes_a_page_brighter_than_words_can_stand_on() {
        for (light, white) in [(1.0, 255.0), (0.8, 204.0), (0.5, 127.5), (0.1, 25.5)] {
            let [r, _, _, hides] = laid(light, [white; 3]);
            let page = r / 255.0 + fx::BRIGHTEST * (1.0 - hides / 255.0);
            assert!(page <= BRIGHTEST + 0.012, "{page} over a cover of {light}");
        }
    }

    #[test]
    fn a_song_comes_out_of_the_one_before_and_a_page_opens_on_the_one_that_plays() {
        let (dark, pale) = (cover(8, |_, _| [20; 3]), cover(8, |_, _| [90; 3]));
        let (one, two, three): (ArtId, ArtId, ArtId) = ("one".into(), "two".into(), "three".into());
        let shade = |copies: &Copies| at(&copies.pixels(), 5, 5)[0];
        let mut copies = Copies::default();
        assert!(copies.follow(Some((&one, (&dark, 0.1))), 0.03, false));
        let first = shade(&copies);
        assert!(!copies.follow(Some((&one, (&dark, 0.1))), 0.03, false), "made again for the same song");
        // The next song's starts from what is seen, and gets there.
        assert!(copies.follow(Some((&two, (&pale, 0.3))), 0.03, false));
        assert_eq!(shade(&copies), first);
        assert!(copies.follow(Some((&two, (&pale, 0.3))), TURN / 2.0, false));
        let halfway = shade(&copies);
        assert!(halfway > first);
        assert!(copies.follow(Some((&two, (&pale, 0.3))), TURN, false), "the last picture of it wasn't told");
        let second = shade(&copies);
        assert!(second > halfway && copies.left == 0.0);
        assert!(!copies.follow(Some((&two, (&pale, 0.3))), 0.03, false));
        // With motion off it changes at once, and so it does behind a page that wasn't open.
        assert!(copies.follow(Some((&one, (&dark, 0.1))), 0.03, true));
        assert_eq!((shade(&copies), copies.left), (first, 0.0));
        copies.seen = false;
        assert!(copies.follow(Some((&three, (&pale, 0.3))), 0.03, false));
        assert_eq!((shade(&copies), copies.left), (second, 0.0));
        // A song without a cover has nothing there, and what there was goes as softly.
        assert!(copies.follow(None, 0.03, false));
        assert_eq!(shade(&copies), second);
        assert!(copies.follow(None, TURN, false) && copies.pixels().iter().all(|channel| *channel == 0));
        assert!(!copies.follow(None, 0.03, false));
        assert!(copies.follow(Some((&one, (&dark, 0.1))), 0.03, false) && copies.left == TURN);
    }
}
