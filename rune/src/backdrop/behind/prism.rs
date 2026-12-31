//! Prism: a hand on the glass splits the light that comes to it from the page's cover. The spectrum swings as the hand
//! moves, and opens the faster that is.

use super::spring::Spring;
use super::{Glass, Hand, Play, Told, halves};
use std::f32::consts::PI;
use tint_song::beat::BeatDetector;

/// How far the spectrum swings to either side at the most, in radians.
const SWINGS: f32 = 0.34;
/// How far it is open under a hand that rests, and at the most.
const OPEN: f32 = 0.62;
const OPENS: f32 = 1.5;
/// How many seconds the light runs over the page once the cover has landed on it.
const LANDS: f32 = 1.1;
pub(super) struct Prism {
    glass: Option<Glass>,
    /// How far the spectrum opens, how far it swings and how rough the glass is, 1 as designed.
    knobs: [f32; 3],
    swing: Spring,
    open: Spring,
    /// Where the light is split, how brightly it is lit, and the cover that it comes from: its middle and how far its
    /// edges are from that.
    split: [f32; 2],
    lit: f32,
    cover: [f32; 3],
    /// How many seconds ago the cover landed.
    landed: Option<f32>,
}

impl Default for Prism {
    fn default() -> Prism {
        let open = Spring::at(OPEN);
        Prism { glass: None, knobs: [1.0; 3], swing: Spring::default(), open, split: [0.0; 2], lit: 0.0, cover: [150.0, 150.0, 117.0], landed: None }
    }
}

impl Play for Prism {
    fn fit(&mut self, glass: Glass, knobs: [f32; 3]) {
        (self.glass, self.knobs) = (Some(glass), knobs);
    }

    /// The light runs once along the page, from the cover to its other end.
    fn land(&mut self, _at: [f32; 2], _half: f32) {
        self.landed = Some(0.0);
    }

    fn step(&mut self, dt: f32, hand: &Hand) -> bool {
        let Some(glass) = self.glass.filter(|_| dt > 0.0) else { return false };
        (self.split, self.lit) = (hand.at, hand.lit);
        if let Some(cover) = hand.cover.filter(|cover| cover.iter().all(|part| part.is_finite())) {
            self.cover = cover;
        }
        let finite = |pace: f32| if pace.is_finite() { pace } else { 0.0 };
        let [x, y] = hand.pace.map(finite);
        if let Some(landed) = &mut self.landed {
            *landed += dt;
            let part = *landed / LANDS;
            self.landed.take_if(|_| part >= 1.0);
            if hand.lit < 0.1 && part < 1.0 {
                let to = [glass.size[0] + 40.0, 60.0];
                let way = |axis: usize| (self.cover[axis] + 170.0 * [1.0, 0.7][axis]) + (to[axis] - self.cover[axis] - 170.0 * [1.0, 0.7][axis]) * BeatDetector::smoothstep(0.0, 1.0, part);
                (self.split, self.lit) = ([way(0), way(1)], (PI * part).sin());
            }
        }
        let swing = (y / 2200.0 - x / 2600.0).clamp(-SWINGS, SWINGS) * self.knobs[1];
        let open = (OPEN + x.hypot(y) / 900.0).min(OPENS) * self.knobs[0];
        let [swings, opens] = [self.swing.step(swing, 0.9, 0.55, dt), self.open.step(open, 0.5, 0.2, dt)];
        self.landed.is_some() || self.lit > 0.0 && (swings || opens)
    }

    fn calm(&mut self) {
        *self = Prism { glass: self.glass, knobs: self.knobs, cover: self.cover, ..Prism::default() };
    }

    fn field(&self) -> [u32; 2] {
        [1, 1]
    }

    fn tell(&mut self, told: &mut Told) {
        let ([x, y], [left, top, _]) = (self.split, self.cover);
        if self.lit <= 0.0 || !(x + y).is_finite() {
            return;
        }
        told.own = [x, y, left, top];
        told.rows = 0..1;
        halves(&[self.swing.at, self.open.at.max(0.05), self.lit, self.knobs[2]], &mut told.cells);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    fn prism() -> Prism {
        let mut prism = Prism::default();
        prism.fit(Glass { size: [700.0, 280.0], rib: 7.0 }, [1.0; 3]);
        prism
    }

    fn hand(pace: [f32; 2]) -> Hand {
        Hand { at: [400.0, 100.0], lit: 1.0, pace, cover: Some([120.0, 130.0, 100.0]) }
    }

    #[test]
    fn it_opens_with_the_hand_s_pace_and_swings_after_it() {
        let mut prism = prism();
        (0..60).for_each(|_| _ = prism.step(FRAME, &hand([700.0, 0.0])));
        assert!(prism.swing.at < -0.2 && prism.open.at > 1.2, "{} {}", prism.swing.at, prism.open.at);
        let seconds = (1..600).find(|_| !prism.step(FRAME, &hand([0.0; 2]))).expect("it rests") as f32 * FRAME;
        assert!((0.8..5.0).contains(&seconds) && prism.swing.at.abs() < 0.01 && (prism.open.at - OPEN).abs() < 0.01, "{seconds} s");
        let mut told = Told::default();
        prism.tell(&mut told);
        assert_eq!((told.own, told.rows.len(), told.cells.len()), ([400.0, 100.0, 120.0, 130.0], 1, 8));
        prism.step(FRAME, &Hand::default());
        let mut told = Told::default();
        prism.tell(&mut told);
        assert!(told.rows.is_empty(), "it is seen with no hand there");
    }

    #[test]
    fn the_light_runs_over_the_page_once_the_cover_has_landed() {
        let mut prism = prism();
        prism.land([130.0; 2], 100.0);
        let (mut lit, mut frames) = (0.0f32, 0);
        while prism.step(FRAME, &Hand::default()) {
            lit = lit.max(prism.lit);
            frames += 1;
        }
        assert!(lit > 0.9 && (60..=70).contains(&frames) && prism.lit == 0.0, "{lit}, {frames}");
    }
}
